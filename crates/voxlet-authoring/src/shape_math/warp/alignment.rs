//! One global rest frame per connected component. Both the harmonic and the
//! local rigidity steps operate on its transformed edges.
use glam::{DMat2, DVec2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    #[default]
    Auto,
    Rigid,
    Similarity,
    Affine,
}

#[derive(Debug, Serialize)]
pub struct ComponentFit {
    pub alignment: Alignment,
    pub handles: usize,
    /// The centered source handles span a well-conditioned plane.
    pub affine_identifiable: bool,
    /// Maximum handle error before harmonic correction. Handles remain exact.
    pub max_residual_px: f64,
}

pub(super) fn covariance(x: DVec2, y: DVec2) -> DVec2 {
    DVec2::new(x.dot(y), x.perp_dot(y))
}

fn similarity(axis: DVec2) -> DMat2 {
    DMat2::from_cols(axis, axis.perp())
}

// Coordinates arrive as f32. Rank and consistency tests use local scale,
// independently of the canvas origin or the units of a geometry-only solve.
const TOLERANCE: f64 = 8. * f32::EPSILON as f64;

/// Solve A u ≈ v by orthogonalizing the smaller source column against
/// the larger one. Avoid differencing two nearly equal squared covariances.
fn affine(
    pairs: impl Iterator<Item = (DVec2, DVec2)>,
    gram: DMat2,
    cross: DMat2,
    energy: f64,
) -> Option<DMat2> {
    let swap = gram.x_axis.x < gram.y_axis.y;
    let (major, rhs) = if swap {
        (gram.y_axis.y, cross.y_axis)
    } else {
        (gram.x_axis.x, cross.x_axis)
    };
    let slope = gram.x_axis.y / major;
    let first = rhs / major;
    let mut norm = 0.;
    let mut second = DVec2::ZERO;
    for (u, v) in pairs {
        let (x, y) = if swap { (u.y, u.x) } else { (u.x, u.y) };
        let perpendicular = y - slope * x;
        norm += perpendicular * perpendicular;
        second += perpendicular * (v - first * x);
    }
    if major * norm <= (TOLERANCE * energy).powi(2) {
        return None;
    }
    let second = second / norm;
    let first = first - slope * second;
    Some(if swap {
        DMat2::from_cols(second, first)
    } else {
        DMat2::from_cols(first, second)
    })
}

pub(super) fn fit(
    mode: Alignment,
    pins: &[usize],
    src: &[DVec2],
    dst: &[DVec2],
) -> Result<(DVec2, DVec2, DMat2, ComponentFit), &'static str> {
    if pins.len() == 1 {
        if matches!(mode, Alignment::Affine | Alignment::Similarity) {
            return Err("one handle only determines translation, use auto or rigid");
        }
        return Ok((
            src[pins[0]],
            dst[pins[0]],
            DMat2::IDENTITY,
            ComponentFit {
                alignment: Alignment::Rigid,
                handles: 1,
                affine_identifiable: false,
                max_residual_px: 0.,
            },
        ));
    }
    let centroid = |v: &[DVec2]| pins.iter().map(|&i| v[i]).sum::<DVec2>() / pins.len() as f64;
    let from = centroid(src);
    let to = centroid(dst);
    let mut gram = DMat2::ZERO;
    let mut cross = DMat2::ZERO;
    let mut c = DVec2::ZERO;
    let mut radius = 0.0_f64;
    for &i in pins {
        let (u, v) = (src[i] - from, dst[i] - to);
        gram += DMat2::from_cols(u * u.x, u * u.y);
        cross += DMat2::from_cols(v * u.x, v * u.y);
        c += covariance(u, v);
        radius = radius.max(v.length());
    }
    let energy = gram.x_axis.x + gram.y_axis.y;
    if energy <= 0. || radius <= 0. {
        return Err("coincident handles cannot determine a transformation");
    }
    let affine = affine(
        pins.iter().map(|&i| (src[i] - from, dst[i] - to)),
        gram,
        cross,
        energy,
    );
    let residual = |matrix: DMat2| {
        pins.iter()
            .map(|&i| (matrix * (src[i] - from)).distance(dst[i] - to))
            .fold(0., f64::max)
    };
    let result = |alignment, matrix| {
        let fit = ComponentFit {
            alignment,
            handles: pins.len(),
            affine_identifiable: affine.is_some(),
            max_residual_px: residual(matrix),
        };
        Ok((from, to, matrix, fit))
    };
    let consistent = |matrix| residual(matrix) <= TOLERANCE * radius;
    let rotation_defined = c.length() > TOLERANCE * energy.sqrt() * radius;
    if matches!(mode, Alignment::Auto | Alignment::Similarity) && rotation_defined {
        let matrix = similarity(c / energy);
        if mode == Alignment::Similarity || consistent(matrix) {
            return result(Alignment::Similarity, matrix);
        }
    }
    if matches!(mode, Alignment::Auto | Alignment::Affine) {
        if let Some(matrix) = affine {
            let scale = matrix.x_axis.length_squared() + matrix.y_axis.length_squared();
            if matrix.determinant() > TOLERANCE * scale {
                if mode == Alignment::Affine || consistent(matrix) {
                    return result(Alignment::Affine, matrix);
                }
            } else if mode == Alignment::Affine {
                return Err("affine fit would reverse orientation or nearly collapse");
            }
        } else if mode == Alignment::Affine {
            return Err("affine alignment needs three well-separated, non-collinear handles");
        }
    }
    if !rotation_defined {
        return Err("handle rotation is ambiguous, check correspondences and handle placement");
    }
    result(Alignment::Rigid, similarity(c.normalize()))
}
