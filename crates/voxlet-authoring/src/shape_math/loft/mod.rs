//! Loft measured cross-sections in a parallel-transported frame. No scene or asset mutation.
mod contact;
mod path;
mod profile;
mod surface;

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

// This is a JSON query returning IDs, frames, triangles and three attributes per
// sample. Bound both the response and the quadratic simple-polygon checks.
const MAX_POINTS: usize = 100_000;
const MAX_AROUND: usize = 512;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub stations: Vec<Station>,
    /// Direction of local +U at the first station, projected off the spine tangent.
    pub first_axis: [f32; 3],
    /// Samples per ring, without duplicating its seam vertex.
    pub around: usize,
    /// Longitudinal subdivisions per successive pair of stations.
    pub steps: usize,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub inward: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    pub id: String,
    pub center: [f32; 3],
    pub profile: Profile,
    /// Interpolated separately from the profile in local UV. Manual roll
    /// rotates both the offset and contour around the spine.
    #[serde(default)]
    pub offset: [f32; 2],
    /// Unwrapped artist roll about the positive tangent, relative to the transported frame.
    #[serde(default)]
    pub twist_deg: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Profile {
    Superellipse {
        /// Positive extents along +U, +V, -U, -V, respectively.
        radii: [f32; 4],
        exponent: f32,
    },
    /// A symmetric stretch of the unit circle. The axes describe shape in the UV
    /// plane without rotating the seam or the station offset with a principal axis.
    Ellipse {
        semi_axes: [f32; 2],
        major_yaw_deg: f32,
    },
    Contour {
        /// Counterclockwise local UV coordinates. Vertex zero identifies the seam.
        vertices: Vec<[f32; 2]>,
        #[serde(default)]
        resample: bool,
    },
}

#[derive(Debug, Serialize)]
pub struct Output {
    /// Stable across geometric edits for the same station and contour correspondence.
    pub topology_id: String,
    pub ids: Vec<String>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub radii: Vec<f32>,
    pub triangles: Vec<[u32; 3]>,
    pub frames: Vec<Frame>,
    pub length: f64,
    pub closure_correction_deg: f64,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Serialize)]
pub struct Frame {
    /// The outgoing interval, or the final interval at t=1 for an open loft.
    pub segment: usize,
    pub fraction: f64,
    pub distance: f64,
    pub center: [f64; 3],
    pub tangent: [f64; 3],
    pub u_axis: [f64; 3],
    pub v_axis: [f64; 3],
    pub area: f64,
    pub perimeter: f64,
    /// Upper bound on support error introduced by equal-perimeter resampling.
    /// Present only at source contour stations that requested it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resample_max_error: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Warning {
    CurvatureRisk {
        ring: usize,
        radius_over_bend: f64,
    },
    FoldRisk {
        ring: usize,
        column: usize,
        min_advance: f64,
    },
    TwistedCell {
        ring: usize,
        column: usize,
        normal_cosine: f64,
    },
    SparseTwist {
        ring: usize,
        step_deg: f64,
    },
    UnevenSpacing {
        ring: usize,
        column: usize,
        along: f64,
        across: f64,
    },
    AbruptSpacing {
        ring: usize,
        column: usize,
        direction: &'static str,
        shortest: f64,
        longest: f64,
    },
    LocalContact {
        first_ring: usize,
        first_column: usize,
        second_ring: usize,
        second_column: usize,
    },
    NonlocalContact {
        first_ring: usize,
        first_column: usize,
        second_ring: usize,
        second_column: usize,
    },
    ContactBudgetExhausted,
}

/// The clipping solver works in f64, but a proposed contour must still be a
/// valid source ring after conversion to the loft's native control precision.
pub(super) fn contour_candidate(poly: &[glam::DVec2]) -> Option<Profile> {
    let mut vertices: Vec<_> = poly.iter().map(|p| p.as_vec2().to_array()).collect();
    vertices.dedup();
    if vertices.len() > 1 && vertices.first() == vertices.last() {
        vertices.pop();
    }
    if !(3..=MAX_AROUND).contains(&vertices.len()) {
        return None;
    }
    profile::contour(&vertices).ok()?;
    Some(Profile::Contour {
        vertices,
        resample: true,
    })
}

pub fn solve(input: &Request) -> Result<Output, String> {
    let topology = layout(input)?;
    let profiles = profile::station_rings(input)?;
    let path = path::sample(input)?;
    surface::build(input, &topology, &profiles, &path)
}

/// Exact number of points, available before constructing any rings or faces.
pub(super) fn point_count(input: &Request) -> Result<usize, String> {
    let count = input.stations.len();
    let min_stations = if input.closed { 3 } else { 2 };
    if count < min_stations {
        return Err("loft needs two stations, or three distinct stations for a loop".into());
    }
    if input.steps == 0 || !(3..=MAX_AROUND).contains(&input.around) {
        return Err(format!(
            "loft requires steps >= 1 and around in 3..={MAX_AROUND}"
        ));
    }
    let tail = usize::from(!input.closed);
    (count - tail)
        .checked_mul(input.steps)
        .and_then(|n| n.checked_add(tail))
        .and_then(|n| n.checked_mul(input.around))
        .filter(|&n| n <= MAX_POINTS)
        .ok_or_else(|| format!("loft exceeds {MAX_POINTS} output vertices; reduce steps or around, or split at a station"))
}

fn layout(input: &Request) -> Result<String, String> {
    point_count(input)?;
    let mut seen = BTreeSet::new();
    let mut controls = 0;
    let mut layout = Vec::with_capacity(input.stations.len());
    for (i, station) in input.stations.iter().enumerate() {
        let id = station.id.as_str();
        if id.trim().is_empty()
            || matches!(id, "." | "..")
            || id.contains(['/', '\\', ':', '\0'])
            || !seen.insert(id)
        {
            return Err(format!("loft station {i} needs a valid unique id"));
        }
        if !station
            .center
            .iter()
            .chain(&station.offset)
            .all(|v| v.is_finite())
            || !station.twist_deg.is_finite()
        {
            return Err(format!(
                "loft station {i} has non-finite coordinates or twist"
            ));
        }
        let (columns, resampled) = match &station.profile {
            Profile::Superellipse { .. } => (0, false),
            // No explicit controls. The second slot distinguishes the material
            // correspondence from the older, principal-axis superellipse.
            Profile::Ellipse { .. } => (0, true),
            Profile::Contour { vertices, resample } => {
                if !(3..=MAX_AROUND).contains(&vertices.len())
                    || (!resample && vertices.len() != input.around)
                {
                    return Err(format!("loft station {i} requires 3..={MAX_AROUND} contour vertices; match around or request resampling"));
                }
                controls += vertices.len();
                (vertices.len(), *resample)
            }
        };
        layout.push((id, columns, resampled));
    }
    if controls > MAX_POINTS {
        return Err(format!(
            "loft exceeds {MAX_POINTS} contour controls; simplify or split the input"
        ));
    }
    // Cache identity only. Never trust it instead of the source geometry revision.
    crate::digest(&(
        "loft1",
        input.closed,
        input.inward,
        input.steps,
        input.around,
        layout,
    ))
}

pub fn example() -> Request {
    let station = |id: &str, center, radii, twist_deg| Station {
        id: id.to_owned(),
        center,
        profile: Profile::Superellipse {
            radii,
            exponent: 2.2,
        },
        offset: [0., 0.],
        twist_deg,
    };
    Request {
        stations: vec![
            station("a", [0., 0., 0.], [1.4, 0.8, 1.1, 0.7], 0.),
            station("b", [0.3, 0., 3.], [1., 0.6, 1., 0.7], 12.),
            station("c", [1.3, 0.2, 5.], [0.4, 0.3, 0.5, 0.3], 18.),
        ],
        first_axis: [1., 0., 0.],
        around: 16,
        steps: 4,
        closed: false,
        inward: false,
    }
}
