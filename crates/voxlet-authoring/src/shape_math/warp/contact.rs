//! Optional swept vertex-edge checks in the continuous linear interpolation
//! of the returned mesh. A surviving interval is a warning, not proof of impact.
use super::{geometry::Adjacency, Deformation};
use glam::DVec2;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContactPolicy {
    Report,
    Reject,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Contact {
    Clear,
    OrientationLost {
        triangle: usize,
        t: f64,
    },
    PossibleContact {
        vertex: usize,
        edge: [usize; 2],
        interval: [f64; 2],
    },
    BudgetExhausted,
}

#[derive(Clone, Copy)]
enum Element {
    Vertex(usize),
    Edge(usize, usize),
}

struct Bounds {
    lo: DVec2,
    hi: DVec2,
    element: Element,
}

// For p on the segment [a,b], cross(p-a,p-b)=0 AND dot(p-a,p-b)<=0.
// Both functions are quadratics. Work in the Bernstein basis so the
// coefficients bound the whole interval, including grazing and collinear times.
#[derive(Clone, Copy)]
struct Predicate {
    coefficients: [DVec2; 3],
    tolerance: f64,
}

impl Predicate {
    fn new(u: [DVec2; 2], v: [DVec2; 2]) -> Self {
        let product = |a: DVec2, b: DVec2| DVec2::new(a.perp_dot(b), a.dot(b));
        let scale = u[0].length().max(u[1].length()) * v[0].length().max(v[1].length());
        Self {
            coefficients: [
                product(u[0], v[0]),
                (product(u[0], v[1]) + product(u[1], v[0])) * 0.5,
                product(u[1], v[1]),
            ],
            tolerance: 128. * f64::EPSILON * scale,
        }
    }
    fn search(
        self,
        start: f64,
        end: f64,
        depth: u8,
        remaining: &mut usize,
    ) -> Result<Option<[f64; 2]>, ()> {
        *remaining = remaining.checked_sub(1).ok_or(())?;
        let [a, b, c] = self.coefficients;
        let eps = self.tolerance;
        if a.x.min(b.x).min(c.x) > eps
            || a.x.max(b.x).max(c.x) < -eps
            || a.y.min(b.y).min(c.y) > eps
        {
            return Ok(None);
        }
        if depth == 0 {
            return Ok(Some([start, end]));
        }
        let (l, r) = ((a + b) * 0.5, (b + c) * 0.5);
        let center = (l + r) * 0.5;
        let mid = (start + end) * 0.5;
        let left = Self {
            coefficients: [a, l, center],
            ..self
        };
        let right = Self {
            coefficients: [center, r, c],
            ..self
        };
        if let Some(interval) = left.search(start, mid, depth - 1, remaining)? {
            return Ok(Some(interval));
        }
        right.search(mid, end, depth - 1, remaining)
    }
}

fn sweep(source: &[DVec2], target: &[DVec2], adj: &Adjacency) -> Result<Contact, ()> {
    use Element::*;
    let mut items = Vec::new();
    for (i, row) in adj.iter().enumerate() {
        let lo = source[i].min(target[i]);
        let hi = source[i].max(target[i]);
        items.push(Bounds {
            lo,
            hi,
            element: Vertex(i),
        });
        for &(j, _) in row {
            if i < j {
                items.push(Bounds {
                    lo: lo.min(source[j]).min(target[j]),
                    hi: hi.max(source[j]).max(target[j]),
                    element: Edge(i, j),
                });
            }
        }
    }
    items.sort_by(|a, b| a.lo.x.total_cmp(&b.lo.x));
    let mut remaining = 8_000_000usize;
    for (i, one) in items.iter().enumerate() {
        for two in &items[i + 1..] {
            if two.lo.x > one.hi.x {
                break;
            }
            remaining = remaining.checked_sub(1).ok_or(())?;
            if two.lo.y > one.hi.y || two.hi.y < one.lo.y {
                continue;
            }
            let (p, a, b) = match (one.element, two.element) {
                (Vertex(p), Edge(a, b)) | (Edge(a, b), Vertex(p)) if p != a && p != b => (p, a, b),
                _ => continue,
            };
            let offset = |i: usize| [source[p] - source[i], target[p] - target[i]];
            let predicate = Predicate::new(offset(a), offset(b));
            if let Some(interval) = predicate.search(0., 1., 32, &mut remaining)? {
                return Ok(Contact::PossibleContact {
                    vertex: p,
                    edge: [a, b],
                    interval,
                });
            }
        }
    }
    Ok(Contact::Clear)
}

pub(super) fn evaluate(
    policy: Option<ContactPolicy>,
    deformation: &[Deformation],
    source: &[DVec2],
    target: &[DVec2],
    adj: &Adjacency,
) -> Result<Option<Contact>, String> {
    let Some(policy) = policy else {
        return Ok(None);
    };
    let result = if let Some((triangle, face)) = deformation
        .iter()
        .enumerate()
        .find(|(_, face)| face.minimum_linear_area_ratio <= 1e-10)
    {
        Contact::OrientationLost {
            triangle,
            t: face.minimum_at,
        }
    } else {
        sweep(source, target, adj).unwrap_or(Contact::BudgetExhausted)
    };
    if policy == ContactPolicy::Reject && !matches!(result, Contact::Clear) {
        return Err(format!(
            "warp linear path: {result:?}; request report mode for the witness"
        ));
    }
    Ok(Some(result))
}
