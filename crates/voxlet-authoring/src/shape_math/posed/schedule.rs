mod drivers;

use super::Request;
use crate::playback::Replay;
use serde::Serialize;
use std::collections::BTreeSet;
use voxlet_compiler::entity::Product;
use voxlet_format::{LoopMode, MotionClip3D};
use voxlet_sim::{observation::ActorPose, skeleton::clip_time, ParamValueSource};

const MAX_SAMPLES: usize = 256;
const DENSE: &str = "posed query exceeds 256 times; provide a shorter times_ms list";

#[derive(Debug, Serialize)]
pub struct AutomaticSampling {
    pub clock_clip: String,
    pub resolved_clip: String,
    pub duration_ms: u32,
    pub last_before_wrap_ms: Option<u32>,
    /// Actual changes of held driver inputs and discrete visibility tracks.
    pub discrete_brackets_ms: BTreeSet<[u32; 2]>,
    /// Consecutive milliseconds spanning changes of active driver intervals.
    pub driver_brackets_ms: BTreeSet<[u32; 2]>,
    /// At least one crossed input has no exactly equal sampled value.
    pub inexact_driver_brackets_ms: BTreeSet<[u32; 2]>,
    /// Per-driver output clamps and saturation of combined morph weights.
    pub clamp_brackets_ms: BTreeSet<[u32; 2]>,
    pub inexact_clamp_brackets_ms: BTreeSet<[u32; 2]>,
    pub schedule_mismatch_ms: BTreeSet<u32>,
}

impl AutomaticSampling {
    // A held parameter can jump *within* one driver interval. Compare the
    // decoded values, even when no continuous driver threshold was crossed.
    fn record_switch<T: PartialEq>(
        &mut self,
        clock: &MotionClip3D,
        bracket: [u32; 2],
        sample: impl Fn(f32) -> T,
    ) -> Result<(), String> {
        let [lo, hi] = bracket;
        let at = |ms| sample(clip_time(clock, f64::from(ms)).progress);
        if lo < hi && at(lo) != at(hi) {
            self.discrete_brackets_ms.insert(bracket);
            if self.discrete_brackets_ms.len() >= MAX_SAMPLES {
                return Err(DENSE.into());
            }
        }
        Ok(())
    }

    pub(super) fn observe(&mut self, time_ms: u32, pose: &ActorPose) {
        // Times come from the initial clip and its action tracks. Keep the
        // actual measurement when an override or variant invalidates that plan.
        if pose.resolved.as_deref() != Some(self.resolved_clip.as_str())
            || clock_name(pose) != Some(self.clock_clip.as_str())
            || pose.clock_ms != f64::from(time_ms)
            || pose.resolved_params.iter().any(|p| {
                matches!(
                    p.source,
                    ParamValueSource::Interaction | ParamValueSource::HostOverride
                )
            })
        {
            self.schedule_mismatch_ms.insert(time_ms);
        }
    }
}

// Explicit direction variants borrow the logical clip's clock and extensions
// but use the resolved clip's bone tracks. Replay rejects implicit remaps
// to an undeclared clip before an observation can reach this schedule.
fn clock_name(pose: &ActorPose) -> Option<&str> {
    if pose.variant_clip.is_some() {
        Some(&pose.requested)
    } else {
        pose.resolved.as_deref()
    }
}

pub(super) fn times(
    input: &Request,
    product: &Product,
    pose: Option<&ActorPose>,
) -> Result<(BTreeSet<u32>, Option<AutomaticSampling>), String> {
    let (times, sampling) = if let Some(pose) = pose {
        let (times, sampling) = compiled_keys(product, pose)?;
        (times, Some(sampling))
    } else {
        if input.times_ms.len() > MAX_SAMPLES {
            return Err(DENSE.into());
        }
        (input.times_ms.iter().copied().collect(), None)
    };
    if times.len() > MAX_SAMPLES {
        return Err(DENSE.into());
    }
    if times.last().is_some_and(|v| *v > Replay::MAX_TIME_MS) {
        return Err("posed time exceeds the isolated replay window".into());
    }
    Ok((times, sampling))
}

fn compiled_keys(
    product: &Product,
    pose: &ActorPose,
) -> Result<(BTreeSet<u32>, AutomaticSampling), String> {
    let rig = product
        .bundle
        .rigs
        .iter()
        .find(|r| r.id == pose.rig_id)
        .ok_or("missing posed rig")?;
    let find = |name: Option<&str>| {
        rig.clips
            .iter()
            .find(|c| Some(c.id.as_str()) == name)
            .ok_or("missing posed clip")
    };
    let resolved = find(pose.resolved.as_deref())?;
    let clock = find(clock_name(pose))?;
    let duration = clock.duration_ms.max(16);
    if duration > Replay::MAX_TIME_MS {
        return Err("posed time exceeds the isolated replay window".into());
    }
    let mut sampling = AutomaticSampling {
        clock_clip: clock.id.clone(),
        resolved_clip: resolved.id.clone(),
        duration_ms: duration,
        last_before_wrap_ms: (clock.mode == LoopMode::Loop).then_some(duration - 1),
        discrete_brackets_ms: BTreeSet::new(),
        driver_brackets_ms: BTreeSet::new(),
        inexact_driver_brackets_ms: BTreeSet::new(),
        clamp_brackets_ms: BTreeSet::new(),
        inexact_clamp_brackets_ms: BTreeSet::new(),
        schedule_mismatch_ms: BTreeSet::new(),
    };
    let mut times = BTreeSet::from([0, duration]);
    let mut add = |t: f32| -> Result<(), String> {
        if !(0.0..=1.0).contains(&t) {
            return Err("invalid compiled key time".into());
        }
        times.insert((f64::from(t) * f64::from(duration)).round() as u32);
        if times.len() > MAX_SAMPLES {
            return Err(DENSE.into());
        }
        Ok(())
    };
    for track in &resolved.tracks {
        for key in &track.keyframes {
            add(key.t)?;
        }
    }
    if let Some((rig_ext, ext)) = rig
        .extensions
        .as_ref()
        .and_then(|e| e.clip_extensions.get(&clock.id).map(|tracks| (e, tracks)))
    {
        for track in ext.param_tracks.iter().chain(&ext.morph_tracks) {
            for key in &track.keyframes {
                add(key.t)?;
            }
        }
        let last = sampling.last_before_wrap_ms.unwrap_or(duration);
        for track in &ext.appearance_tracks {
            for &(t, _) in &track.visibility_keys {
                add(t)?;
                let bracket = key_bracket(clock, t, true, last);
                sampling.record_switch(clock, bracket, |u| track.visible_at(u))?;
            }
        }
        drivers::collect(&mut sampling, clock, product, rig_ext, ext)?;
    }

    // Keep every previous midpoint even when a newly discovered crossing
    // divides that interval. Do not silently thin dense schedules.
    let middle: Vec<_> = times
        .iter()
        .zip(times.iter().skip(1))
        .map(|(&a, &b)| a + (b - a) / 2)
        .collect();
    times.extend(middle);
    times.extend(sampling.last_before_wrap_ms);
    for bracket in sampling
        .driver_brackets_ms
        .iter()
        .chain(&sampling.discrete_brackets_ms)
        .chain(&sampling.clamp_brackets_ms)
    {
        times.extend(*bracket);
    }
    Ok((times, sampling))
}

// A held key takes effect at equality. The linear sampler still evaluates
// the preceding interval at an interior key, including its short-span floor.
fn key_bracket(clock: &MotionClip3D, key: f32, held: bool, last: u32) -> [u32; 2] {
    if held && key == 0. {
        return [0, 0];
    }
    let mut lo = 0;
    let mut hi = last + 1;
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        let t = clip_time(clock, f64::from(mid)).progress;
        if t < key || (!held && t == key) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    [lo, hi.min(last)]
}

// Each interval has a fixed set of active linear pieces. Locate changes in
// threshold rank in either direction using the player's integer-ms clock.
fn crossings(
    clock: &MotionClip3D,
    bounds: &BTreeSet<u32>,
    sample: impl Fn(f32) -> Result<(usize, f32), String>,
    threshold: impl Fn(usize) -> f32,
    brackets: &mut BTreeSet<[u32; 2]>,
    inexact: &mut BTreeSet<[u32; 2]>,
) -> Result<(), String> {
    let at = |ms| {
        let (rank, value) = sample(clip_time(clock, f64::from(ms)).progress)?;
        if !value.is_finite() {
            return Err("non-finite posed driver value".to_string());
        }
        Ok((rank, value))
    };
    let mut left = 0;
    let mut start = at(0)?;
    for &right in bounds {
        let end = at(right)?;
        while start.0 != end.0 {
            // Search changes in sample rank instead of iterating all
            // knots. This also brackets descending and sub-ms crossings.
            let mut lo = left;
            let mut hi = right;
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if at(mid)?.0 == start.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let before = at(lo)?;
            let after = at(hi)?;
            let knot = threshold(before.0.min(after.0));
            let bracket = [lo, hi];
            brackets.insert(bracket);
            if brackets.len() >= MAX_SAMPLES {
                return Err(DENSE.into());
            }
            if before.0.abs_diff(after.0) > 1 || (before.1 != knot && after.1 != knot) {
                inexact.insert(bracket);
            }
            left = hi;
            start = after;
        }
        left = right;
        start = end;
    }
    Ok(())
}
