use glam::Vec3;

struct Segment {
    start: Vec3,
    end: Vec3,
    direction: Vec3,
    length: f32,
    prefix: f32,
}

impl Segment {
    fn project(&self, point: Vec3) -> (f32, f32) {
        let along = (point - self.start)
            .dot(self.direction)
            .clamp(0., self.length);
        let nearest = self.start + self.direction * along;
        (self.prefix + along, nearest.distance(point))
    }
}

/// Follow the path in order. A crossing in the middle of an unrelated
/// segment cannot start the stroke or jump across a self-intersection.
pub(super) struct Trace {
    segments: Vec<Segment>,
    length: f32,
    current: usize,
    travelled: f32,
    touching: bool,
    previous: Option<Vec3>,
}

impl Trace {
    pub(super) fn new(path: &[[f32; 3]]) -> Result<Self, String> {
        if !(2..=64).contains(&path.len()) {
            return Err("trace needs 2..64 local path points".into());
        }
        let mut segments = Vec::new();
        let mut length = 0.;
        for pair in path.windows(2) {
            let start = Vec3::from(pair[0]);
            let end = Vec3::from(pair[1]);
            let delta = end - start;
            let len = delta.length();
            if len <= 1e-6 || !(length + len).is_finite() {
                return Err("trace needs finite, distinct adjacent path points".into());
            }
            segments.push(Segment {
                start,
                end,
                direction: delta / len,
                length: len,
                prefix: length,
            });
            length += len;
        }
        Ok(Self {
            segments,
            length,
            current: 0,
            travelled: 0.,
            touching: false,
            previous: None,
        })
    }

    pub(super) fn sample(&mut self, point: Vec3, radius: f32) -> f32 {
        if self.travelled >= self.length {
            return 1.;
        }
        // At high speed the source can pass the entire contact radius
        // between two adjacent millisecond samples.
        let previous = self.previous.replace(point).unwrap_or(point);
        let step = point - previous;
        let touched = |p: Vec3| {
            let n = step.length_squared();
            let u = if n > 0. {
                ((p - previous).dot(step) / n).clamp(0., 1.)
            } else {
                0.
            };
            (previous + step * u).distance(p) <= radius
        };
        let segment = &self.segments[self.current];
        if !self.touching {
            let cursor = segment.start + segment.direction * (self.travelled - segment.prefix);
            // Approaching a stroke backwards must not reveal the near end.
            if step.dot(segment.direction) < 0. || !touched(cursor) {
                return self.travelled / self.length;
            }
        }
        let (mut along, mut distance) = segment.project(point);
        // At a corner prefer the next segment only while within reach of
        // the join. Reversing or lifting the source never erases a stroke.
        while let Some(next) = self.segments.get(self.current + 1) {
            if !touched(self.segments[self.current].end) {
                break;
            }
            let (next_along, next_distance) = next.project(point);
            if next_distance >= distance || (next_distance > radius && !touched(next.end)) {
                break;
            }
            (along, distance) = (next_along, next_distance);
            self.current += 1;
        }
        let active = &self.segments[self.current];
        if distance > radius && along >= active.prefix + active.length && touched(active.end) {
            along = active.prefix + active.length;
            distance = 0.;
        }
        self.touching = distance <= radius;
        if self.touching {
            self.travelled = self.travelled.max(along);
        }
        // Source and target positions are independent f32 transforms.
        if self.travelled >= 0.9999 * self.length
            && touched(active.end)
            && self.current + 1 == self.segments.len()
        {
            self.travelled = self.length;
        }
        self.travelled / self.length
    }
}
