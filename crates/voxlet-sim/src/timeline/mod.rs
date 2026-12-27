//! Integer sampling and event boundaries shared by offline and interactive playback.

/// The half-open interval [0, duration_ms). Derive every request from its
/// absolute frame index so fractional frame durations never accumulate drift.
pub fn sample_times(
    duration_ms: u64,
    fps: u32,
) -> Result<impl ExactSizeIterator<Item = u64>, String> {
    if fps == 0 {
        return Err("frame rate must be positive".into());
    }
    let count = (u128::from(duration_ms) * u128::from(fps)).div_ceil(1000);
    let count = u32::try_from(count).map_err(|_| "frame count exceeds u32")?;
    Ok((0..count).map(move |i| u64::from(i) * 1000 / u64::from(fps)))
}

/// Advance the old state for a positive interval, or apply an entire batch
/// at its boundary with zero elapsed time. Each step owns one evaluation.
/// Present only the final evaluation at the requested time.
#[derive(Debug)]
pub struct TimelineStep<'a, T> {
    pub time_ms: u64,
    pub dt_ms: u32,
    pub events: &'a [T],
    pub present: bool,
}

/// A forward-only cursor over events in nondecreasing timestamp order.
/// Preserve source order for equal timestamps when sorting. To rewind,
/// recreate the cursor and replay into fresh simulation and effect state.
pub struct Timeline<'a, T> {
    remaining: &'a [T],
    timestamp: fn(&T) -> u64,
    time_ms: u64,
}

impl<'a, T> Timeline<'a, T> {
    pub fn from_sorted(events: &'a [T], timestamp: fn(&T) -> u64) -> Result<Self, String> {
        if !events.is_sorted_by_key(timestamp) {
            return Err("timeline events must be sorted by time".into());
        }
        Ok(Self {
            remaining: events,
            timestamp,
            time_ms: 0,
        })
    }

    fn next_event_ms(&self) -> Option<u64> {
        self.remaining.first().map(self.timestamp)
    }

    /// Consume in order, including events exactly at the target. As in
    /// reset_and_seek, cap replay steps at 50 ms. A zero-length request
    /// evaluates once without replaying an already consumed batch.
    pub fn steps_to(
        &mut self,
        target_ms: u64,
    ) -> Result<impl Iterator<Item = TimelineStep<'a, T>> + '_, String> {
        if target_ms < self.time_ms {
            return Err("timeline cannot run backwards".into());
        }
        let mut done = false;
        Ok(std::iter::from_fn(move || {
            if done {
                return None;
            }
            let next = self.next_event_ms().unwrap_or(target_ms).min(target_ms);
            let dt_ms = (next - self.time_ms).min(50) as u32;
            let events = if dt_ms == 0 {
                let count = self
                    .remaining
                    .iter()
                    .take_while(|event| (self.timestamp)(event) == self.time_ms)
                    .count();
                let (batch, rest) = self.remaining.split_at(count);
                self.remaining = rest;
                batch
            } else {
                &[]
            };
            self.time_ms += u64::from(dt_ms);
            done = self.time_ms == target_ms && self.next_event_ms() != Some(target_ms);
            Some(TimelineStep {
                time_ms: self.time_ms,
                dt_ms,
                events,
                present: done,
            })
        }))
    }
}

#[cfg(test)]
mod tests;
