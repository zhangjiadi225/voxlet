//! A response's abscissa and a driver's input are different quantities.
//! Only invert paths where increasing one master has a known direction.
//! Use the original channel evaluator for the actual numerical values.
use super::super::super::{channels::envelope, Axis as Master, Channel};
use super::{Meter, Session};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) enum Route {
    Constant(f64),
    Axis(usize, i8),
    Other,
}

impl Route {
    fn product(self, other: Self) -> Self {
        use Route::*;
        match (self, other) {
            (Constant(x), _) | (_, Constant(x)) if x == 0. => Constant(0.),
            (Constant(a), Constant(b)) => Constant(a * b),
            (Axis(i, a), Constant(b)) | (Constant(b), Axis(i, a)) => {
                Axis(i, if b < 0. { -a } else { a })
            }
            // Products of two varying inputs can turn even for a single axis.
            _ => Other,
        }
    }

    fn response(self, channel: &Channel) -> Self {
        if channel.curve.is_empty() {
            return self;
        }
        let mut sign = 0;
        for pair in channel.curve.windows(2) {
            let (a, b) = (pair[0][1], pair[1][1]);
            if a == b {
                continue;
            }
            let direction = if a < b { 1 } else { -1 };
            if sign != 0 && sign != direction {
                return Self::Other;
            }
            sign = direction;
        }
        if sign == 0 {
            return Self::Constant(f64::from(channel.curve[0][1] as f32));
        }
        self.product(Self::Constant(f64::from(sign)))
    }
}

pub(super) struct Mapping {
    pub input: Route,
    pub output: Route,
}

// Two phase tracks may drive the same direct master with opposite gains.
// Combine those slopes before deciding the sign. An upstream rounded
// channel is not affine for this purpose, even if its parent was.
fn affine(
    channel: &Channel,
    previous: &BTreeMap<&str, Route>,
    masters: &[Master],
    ms: u32,
) -> Route {
    let mut axis = None;
    let (mut slope, mut magnitude) = (0.0_f64, 0.0_f64);
    for t in &channel.terms {
        let mut k = t.gain * envelope(&t.envelope, ms);
        if k == 0. {
            continue;
        }
        if !t.window.is_empty() {
            return Route::Other;
        }
        let mut term_axis = None;
        for id in &t.factors {
            match previous.get(id.as_str()).copied() {
                Some(Route::Constant(x)) => k *= x,
                Some(Route::Axis(i, _)) if term_axis.is_none() && &masters[i].name == id => {
                    term_axis = Some(i)
                }
                _ => return Route::Other,
            }
        }
        let Some(i) = term_axis else {
            continue;
        };
        if k == 0. {
            continue;
        }
        if axis.is_some_and(|j| j != i) {
            return Route::Other;
        }
        axis = Some(i);
        slope += k;
        magnitude += k.abs();
    }
    let uncertain = (channel.terms.len() as f64 + 8.) * f64::EPSILON * magnitude;
    match axis {
        Some(i) if slope.abs() > uncertain => Route::Axis(i, if slope < 0. { -1 } else { 1 }),
        _ => Route::Other,
    }
}

fn input_route(
    channel: &Channel,
    previous: &BTreeMap<&str, Route>,
    masters: &[Master],
    ms: u32,
) -> Route {
    let route = |id: &String| previous.get(id.as_str()).copied().unwrap_or(Route::Other);
    let mut amount = Route::Constant(0.);
    for t in &channel.terms {
        let weight = t.gain * envelope(&t.envelope, ms);
        if weight == 0. {
            continue;
        }
        if t.window
            .keys()
            .any(|id| !matches!(route(id), Route::Constant(_)))
        {
            return Route::Other;
        }
        // A fixed window scales a term by a nonnegative constant.
        let term = t
            .factors
            .iter()
            .fold(Route::Constant(weight), |r, id| r.product(route(id)));
        match (amount, term) {
            (_, Route::Constant(_)) => {}
            (Route::Constant(_), Route::Axis(..)) => amount = term,
            (Route::Axis(i, s), Route::Axis(j, d)) if i == j && s == d => {}
            (Route::Axis(i, _), Route::Axis(j, _)) if i == j => {
                return affine(channel, previous, masters, ms)
            }
            _ => return Route::Other,
        }
    }
    amount
}

pub(super) fn classify(run: &Session<'_, '_, '_>, meter: &mut Meter) -> Vec<Vec<Mapping>> {
    let req = run.input;
    if req.channels.is_empty() {
        return Vec::new();
    }
    let mut frames = Vec::new();
    let cost = 3 * run.controls.work
        + req
            .channels
            .iter()
            .map(|c| c.curve.len() as u64)
            .sum::<u64>();
    for (f, &ms) in req.times_ms.iter().enumerate() {
        if !meter.charge(cost) {
            break;
        }
        let mut previous = BTreeMap::new();
        for (i, a) in req.axes.iter().enumerate() {
            previous.insert(a.name.as_str(), Route::Axis(i, 1));
        }
        for (id, &x) in req.signals.keys().zip(run.controls.frozen(f)) {
            previous.insert(id.as_str(), Route::Constant(f64::from(x)));
        }
        let initial = run.controls.expand(&run.controls.start, f).ok();
        let mut mappings = Vec::with_capacity(req.channels.len());
        for (i, c) in req.channels.iter().enumerate() {
            let input = input_route(c, &previous, &req.axes, ms);
            let output = if matches!(input, Route::Constant(_)) {
                // The sign after bias, rounding and response matters if a
                // subsequent channel multiplies by this frozen expression.
                initial
                    .as_ref()
                    .map(|v| Route::Constant(f64::from(v[req.axes.len() + i])))
                    .unwrap_or(Route::Other)
            } else {
                input.response(c)
            };
            previous.insert(c.name.as_str(), output);
            mappings.push(Mapping { input, output });
        }
        frames.push(mappings);
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn two_frozen_phases_can_reverse_a_master_without_a_second_axis() {
        let c: Channel = serde_json::from_value(json!({"name":"out","terms":[
            {"factors":["x","a"]}, {"factors":["x","b"],"gain":-0.5,
             "envelope":[{"ms":0,"value":0.5},{"ms":100,"value":1.5}]}
        ]}))
        .unwrap();
        let masters = [Master {
            name: "x".into(),
            range: [0., 1.],
            start: 0.,
            cost: 1.,
        }];
        let routes = BTreeMap::from([
            ("x", Route::Axis(0, 1)),
            ("a", Route::Constant(0.25)),
            ("b", Route::Constant(0.5)),
        ]);
        assert!(matches!(
            input_route(&c, &routes, &masters, 0),
            Route::Axis(0, 1)
        ));
        assert!(matches!(
            input_route(&c, &routes, &masters, 50),
            Route::Other
        ));
        assert!(matches!(
            input_route(&c, &routes, &masters, 100),
            Route::Axis(0, -1)
        ));
    }
}
