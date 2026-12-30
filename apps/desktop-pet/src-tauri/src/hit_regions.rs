//! Click-through is decided at the native cursor, including while the WebView
//! receives no pointer events. The imported player publishes only visible spans.
use serde::Deserialize;

const DEFAULT_HIT_REGION: [f64; 4] = [0.18, 0.14, 0.82, 0.90];

#[derive(Clone, Copy)]
pub struct WindowMetrics {
    pub inner_x: i32,
    pub inner_y: i32,
    pub inner_width: u32,
    pub inner_height: u32,
    pub scale_factor: f64,
    pub cursor_scale: f64,
}

impl WindowMetrics {
    fn local(self, [x, y]: [f64; 2]) -> Option<[f64; 2]> {
        // On macOS Tao reports mouseLocation in primary-display pixels, but
        // inner_position and inner_size use this window's backing scale.
        if !self.scale_factor.is_finite()
            || self.scale_factor <= 0.
            || !self.cursor_scale.is_finite()
            || self.cursor_scale <= 0.
            || self.inner_width == 0
            || self.inner_height == 0
            || !x.is_finite()
            || !y.is_finite()
        {
            return None;
        }
        let ratio = self.scale_factor / self.cursor_scale;
        Some([
            x * ratio - f64::from(self.inner_x),
            y * ratio - f64::from(self.inner_y),
        ])
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PetHitSample {
    epoch: u64,
    revision: u64,
    load_generation: u64,
    frame_id: u64,
    regions: Vec<[f64; 4]>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DragToken {
    epoch: u64,
    revision: u64,
    load_generation: u64,
    seq: u64,
}

fn sanitize(mut regions: Vec<[f64; 4]>) -> Vec<[f64; 4]> {
    regions.retain_mut(|r| {
        if !r.iter().all(|v| v.is_finite()) {
            return false;
        }
        for v in &mut *r {
            *v = v.clamp(0., 1.);
        }
        r[0] < r[2] && r[1] < r[3]
    });
    regions
}

pub struct PetHitState {
    regions: Vec<[f64; 4]>,
    epoch: u64,
    revision: u64,
    drag_seq: u64,
    last_frame: Option<(u64, u64)>,
    cursor: Option<[f64; 2]>,
    scale: Option<f64>,
    drag_active: bool,
    last_ignored: bool,
    destroyed: bool,
    hidden: bool,
}

impl Default for PetHitState {
    fn default() -> Self {
        Self {
            regions: vec![DEFAULT_HIT_REGION],
            epoch: 0,
            revision: 0,
            drag_seq: 0,
            last_frame: None,
            cursor: None,
            scale: None,
            drag_active: false,
            last_ignored: false,
            destroyed: false,
            hidden: false,
        }
    }
}

impl PetHitState {
    /// Native epochs survive JavaScript reloads. A late sample from a closed
    /// player cannot replace the regular companion's toolbar or reset a drag.
    pub fn begin_player(&mut self) -> u64 {
        self.epoch += 1;
        self.revision = 0;
        self.drag_seq = 0;
        self.last_frame = Some((0, 0));
        self.cursor = None;
        self.regions.clear();
        self.cancel_drag();
        self.epoch
    }

    pub fn end_player(&mut self, epoch: u64) {
        if epoch == self.epoch && self.last_frame.is_some() {
            self.set_legacy_hit_regions(vec![DEFAULT_HIT_REGION]);
        }
    }

    pub fn player_revision(&self) -> Option<[u64; 2]> {
        self.last_frame
            .filter(|_| !self.destroyed)
            .map(|_| [self.epoch, self.revision])
    }

    pub fn set_legacy_hit_regions(&mut self, regions: Vec<[f64; 4]>) {
        // A transparent Home waiting for its first frame has no hit targets.
        // Invalid rectangles or a late clear from Home must not disable a player.
        let clear = regions.is_empty() && self.last_frame.is_none();
        let regions = sanitize(regions);
        if self.destroyed || (regions.is_empty() && !clear) {
            return;
        }
        if self.last_frame.take().is_some() {
            self.cancel_drag();
        }
        self.regions = regions;
    }

    /// Echo the accepted revision. An in-flight layout for an earlier scale
    /// gets the current revision back and must be measured again.
    pub fn apply_hit_sample(&mut self, sample: PetHitSample) -> Option<u64> {
        let last = self.last_frame?;
        let next = (sample.load_generation, sample.frame_id);
        if self.destroyed || sample.epoch != self.epoch || next < last {
            return None;
        }
        if self.revision != sample.revision {
            return Some(self.revision);
        }
        if next.0 != last.0 {
            self.cancel_drag();
        }
        self.last_frame = Some(next);
        self.regions = sanitize(sample.regions);
        Some(self.revision)
    }

    pub fn set_drag_active(&mut self, active: bool, token: Option<DragToken>) -> bool {
        if self.destroyed || self.hidden {
            return false;
        }
        match (self.last_frame, token) {
            (Some((generation, _)), Some(t))
                if t.epoch == self.epoch
                    && t.revision == self.revision
                    && t.load_generation == generation
                    && t.seq > self.drag_seq =>
            {
                self.drag_seq = t.seq
            }
            (None, None) => {} // The regular companion and its resize handle.
            _ => return false,
        }
        self.drag_active = active;
        true
    }
    pub fn cursor(&self) -> Option<[f64; 2]> {
        self.cursor
    }
    pub fn apply_ignore<E>(
        &mut self,
        ignore: bool,
        apply: impl FnOnce(bool) -> Result<(), E>,
    ) -> Result<(), E> {
        apply(ignore)?;
        self.last_ignored = ignore;
        Ok(())
    }
    pub fn reset_click_through(&mut self) {
        self.invalidate_input();
        if self.regions.is_empty() && self.last_frame.is_none() {
            self.regions.push(DEFAULT_HIT_REGION);
        }
    }
    fn cancel_drag(&mut self) {
        self.drag_active = false;
    }
    pub fn invalidate_input(&mut self) {
        self.cancel_drag();
        self.revision += 1;
    }
    pub fn on_scale_factor_changed(&mut self, scale: f64) {
        self.invalidate_input();
        self.cursor = None;
        self.scale = Some(scale);
        // A static normalized drop target survives a scale change. Pixel
        // samples must be refreshed before the new scale can intercept clicks.
        if self.last_frame.is_some_and(|(_, frame)| frame > 0) {
            self.regions.clear();
        }
    }
    pub fn on_window_hidden(&mut self) {
        if !self.hidden {
            self.invalidate_input();
            self.hidden = true;
        }
        self.cursor = None;
    }
    pub fn on_window_destroyed(&mut self) {
        self.destroyed = true;
        self.on_window_hidden();
    }

    pub fn poll_cursor(&mut self, metrics: WindowMetrics, cursor: [f64; 2]) -> Option<bool> {
        self.cursor = None;
        if self.destroyed {
            return None;
        }
        self.hidden = false;
        let [mut x, mut y] = metrics.local(cursor)?;
        if self.scale.is_some_and(|s| s != metrics.scale_factor) {
            self.on_scale_factor_changed(metrics.scale_factor);
        }
        self.scale = Some(metrics.scale_factor);
        if self.last_frame.is_some() {
            // Hit regions are half-open. Sample the center to avoid treating
            // f32-normalized edges as the neighbour due to rounding.
            x = x.floor() + 0.5;
            y = y.floor() + 0.5;
        }
        x /= f64::from(metrics.inner_width);
        y /= f64::from(metrics.inner_height);
        if (0.0..1.).contains(&x) && (0.0..1.).contains(&y) {
            self.cursor = Some([x, y]);
        }
        let inside = self
            .regions
            .iter()
            .any(|&[l, t, r, b]| (l..r).contains(&x) && (t..b).contains(&y));
        let ignore = !self.drag_active && !inside;
        (ignore != self.last_ignored).then_some(ignore)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: WindowMetrics = WindowMetrics {
        inner_x: -1920,
        inner_y: 40,
        inner_width: 960,
        inner_height: 480,
        scale_factor: 2.,
        cursor_scale: 2.,
    };

    fn sample(epoch: u64, generation: u64, frame: u64) -> PetHitSample {
        serde_json::from_value(serde_json::json!({
            "epoch":epoch, "revision":0, "loadGeneration":generation, "frameId":frame,
            "regions":[[0.25,0.,0.5,1.]]
        }))
        .unwrap()
    }

    fn drag(epoch: u64, generation: u64, revision: u64, seq: u64) -> Option<DragToken> {
        Some(DragToken {
            epoch,
            load_generation: generation,
            revision,
            seq,
        })
    }

    fn poll(state: &mut PetHitState, screen: WindowMetrics, cursor: [f64; 2]) -> Option<bool> {
        let ignore = state.poll_cursor(screen, cursor)?;
        state.apply_ignore(ignore, |_| Ok::<_, ()>(())).unwrap();
        Some(ignore)
    }

    #[test]
    fn loading_home_clears_stale_targets_without_affecting_an_imported_player() {
        let mut state = PetHitState::default();
        let center = [-1440., 280.];
        state.set_legacy_hit_regions(vec![]);
        assert_eq!(poll(&mut state, SCREEN, center), Some(true));
        state.set_legacy_hit_regions(vec![DEFAULT_HIT_REGION]);
        assert_eq!(poll(&mut state, SCREEN, center), Some(false));
        state.set_legacy_hit_regions(vec![[0., 0., f64::NAN, 1.]]);
        assert_eq!(state.regions, [DEFAULT_HIT_REGION]);

        let epoch = state.begin_player();
        state.apply_hit_sample(sample(epoch, 1, 1));
        state.set_legacy_hit_regions(vec![]);
        assert_eq!(state.player_revision(), Some([epoch, 0]));
        assert_eq!(state.regions, [[0.25, 0., 0.5, 1.]]);
    }

    #[test]
    fn old_window_generation_or_frame_cannot_reset_capture() {
        let mut state = PetHitState::default();
        let epoch = state.begin_player();
        assert_eq!(state.apply_hit_sample(sample(epoch, 2, 10)), Some(0));
        assert!(state.set_drag_active(true, drag(epoch, 2, 0, 1)));
        for old in [
            sample(epoch, 1, 90),
            sample(epoch, 2, 9),
            sample(epoch - 1, 3, 30),
        ] {
            assert_eq!(state.apply_hit_sample(old), None);
            assert!(state.drag_active);
        }
        assert_eq!(state.apply_hit_sample(sample(epoch, 2, 10)), Some(0));
        assert!(state.drag_active);
        assert_eq!(state.apply_hit_sample(sample(epoch, 3, 1)), Some(0));
        assert!(!state.drag_active);
        assert!(!state.set_drag_active(true, drag(epoch, 2, 0, 2)));
        state.set_legacy_hit_regions(vec![DEFAULT_HIT_REGION]);
        assert_eq!(state.apply_hit_sample(sample(epoch, 4, 1)), None);
        let new_epoch = state.begin_player();
        assert_eq!(state.apply_hit_sample(sample(epoch, 4, 2)), None);
        assert_eq!(state.apply_hit_sample(sample(new_epoch, 0, 0)), Some(0));
    }

    #[test]
    fn reordered_commands_and_cancelled_drags_cannot_restore_capture() {
        let mut state = PetHitState::default();
        let epoch = state.begin_player();
        state.apply_hit_sample(sample(epoch, 1, 1));
        assert!(!state.set_drag_active(true, None));
        assert!(state.set_drag_active(false, drag(epoch, 1, 0, 2)));
        assert!(!state.set_drag_active(true, drag(epoch, 1, 0, 1)));
        assert!(!state.drag_active);
        assert!(state.set_drag_active(true, drag(epoch, 1, 0, 3)));
        state.invalidate_input(); // focus lost
        assert!(!state.set_drag_active(true, drag(epoch, 1, 0, 4)));
        assert!(!state.drag_active);
        assert!(state.set_drag_active(true, drag(epoch, 1, 1, 5)));
        assert!(!state.set_drag_active(false, drag(epoch, 1, 0, 6)));
        assert!(state.drag_active);
        state.reset_click_through();
        assert!(!state.drag_active);
        assert!(!state.set_drag_active(true, drag(epoch, 1, 1, 7)));
        assert!(state.set_drag_active(true, drag(epoch, 1, 2, 8)));
        state.on_window_hidden();
        state.on_window_hidden();
        assert_eq!(state.player_revision(), Some([epoch, 3]));
        assert!(!state.set_drag_active(true, drag(epoch, 1, 3, 9)));
        assert!(!state.drag_active);
    }

    #[test]
    fn end_player_restores_default_without_overwriting_new_player_or_home() {
        let mut state = PetHitState::default();
        let epoch = state.begin_player();
        state.apply_hit_sample(sample(epoch, 1, 1));
        assert!(state.set_drag_active(true, drag(epoch, 1, 0, 1)));
        state.end_player(epoch);
        assert!(!state.drag_active);
        assert_eq!(state.regions, [DEFAULT_HIT_REGION]);
        assert!(!state.set_drag_active(true, drag(epoch, 1, 0, 2)));
        let next = state.begin_player();
        state.apply_hit_sample(sample(next, 1, 1));
        state.end_player(epoch);
        assert_eq!(state.player_revision(), Some([next, 0]));
        assert!(!state.set_drag_active(true, drag(epoch, 1, 0, 3)));
        let home = vec![[0.1, 0.1, 0.2, 0.2]];
        state.set_legacy_hit_regions(home.clone());
        state.end_player(next);
        assert_eq!(state.regions, home);
        assert!(state.set_drag_active(true, None));
        assert!(state.set_drag_active(false, None));
    }

    #[test]
    fn macos_physical_cursor_and_window_may_have_different_scales() {
        let external = WindowMetrics {
            inner_x: 1500,
            scale_factor: 1.,
            ..SCREEN
        };
        assert_eq!(external.local([3200., 200.]), Some([100., 60.]));
        let retina = WindowMetrics {
            cursor_scale: 1.,
            ..SCREEN
        };
        assert_eq!(retina.local([-800., 200.]), Some([320., 360.]));
        let mut state = PetHitState::default();
        let epoch = state.begin_player();
        state.apply_hit_sample(sample(epoch, 1, 0));
        state.on_scale_factor_changed(1.);
        assert_eq!(state.regions, [[0.25, 0., 0.5, 1.]]);
        assert_eq!(state.player_revision(), Some([epoch, 1]));
    }

    #[test]
    fn physical_cursor_hits_half_open_span_on_secondary_display() {
        let mut state = PetHitState::default();
        let epoch = state.begin_player();
        state.apply_hit_sample(sample(epoch, 1, 1));
        assert_eq!(poll(&mut state, SCREEN, [-1681., 60.]), Some(true));
        assert!(state.cursor().is_some());
        assert_eq!(poll(&mut state, SCREEN, [-1680., 60.]), Some(false));
        assert_eq!(state.cursor(), Some([240.5 / 960., 20.5 / 480.]));
        assert_eq!(state.poll_cursor(SCREEN, [-1440., 60.]), Some(true));
        assert!(state.apply_ignore(true, |_| Err(())).is_err());
        assert_eq!(poll(&mut state, SCREEN, [-1440., 60.]), Some(true));
        assert_eq!(poll(&mut state, SCREEN, [-1440., 60.]), None);
        assert!(state.set_drag_active(true, drag(epoch, 1, 0, 1)));
        assert_eq!(poll(&mut state, SCREEN, [-2040., 60.]), Some(false));
        assert!(state.cursor().is_none());
        let across = WindowMetrics {
            scale_factor: 1.5,
            cursor_scale: 1.5,
            ..SCREEN
        };
        assert_eq!(poll(&mut state, across, [-1680., 60.]), Some(true));
        assert!(!state.drag_active && state.regions.is_empty());
        assert_eq!(state.apply_hit_sample(sample(epoch, 1, 1)), Some(1));
        assert!(state.regions.is_empty());
        assert!(!state.set_drag_active(true, drag(epoch, 1, 0, 2)));
        let mut fresh = sample(epoch, 1, 1);
        fresh.revision = 1;
        assert_eq!(state.apply_hit_sample(fresh), Some(1));
        assert_eq!(poll(&mut state, across, [-1680., 60.]), Some(false));
    }

    #[test]
    fn invalid_coordinates_and_closed_windows_do_not_reuse_input() {
        let mut state = PetHitState::default();
        let epoch = state.begin_player();
        let mut empty = sample(epoch, 1, 1);
        empty.regions = vec![[0., 0., f64::NAN, 1.], [-0.5, 0., -0.3, 1.]];
        assert_eq!(state.apply_hit_sample(empty), Some(0));
        state.reset_click_through();
        assert!(state.regions.is_empty());
        for bad in [
            WindowMetrics {
                inner_width: 0,
                ..SCREEN
            },
            WindowMetrics {
                scale_factor: f64::NAN,
                ..SCREEN
            },
        ] {
            state.poll_cursor(SCREEN, [-1440., 60.]);
            assert!(state.cursor().is_some());
            assert_eq!(state.poll_cursor(bad, [-1440., 60.]), None);
            assert!(state.cursor().is_none());
        }
        assert!(state.set_drag_active(true, drag(epoch, 1, 1, 1)));
        state.on_window_destroyed();
        assert!(!state.drag_active);
        assert_eq!(state.apply_hit_sample(sample(epoch, 2, 1)), None);
        assert_eq!(state.poll_cursor(SCREEN, [-1440., 60.]), None);
    }
}
