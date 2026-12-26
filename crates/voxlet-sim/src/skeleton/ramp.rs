//! A smooth two-bone skin has a spatially varying weight. The decoded
//! influences own point centers. Estimate the derivative only for fields
//! consistent with *all* stored weights, without changing the asset codec.
use glam::{DMat4, DVec4, Vec3, Vec4};
use voxlet_format::SurfelAsset;

fn fit(asset: &SurfelAsset) -> Option<Vec4> {
    let skin = asset.skin.as_ref()?;
    if skin.joint_palette.len() != 2
        || !skin.extended_joints.is_empty()
        || skin.influences.len() != asset.points.len()
    {
        return None;
    }
    let min = Vec3::from(asset.bounds_min).as_dvec3();
    let span = Vec3::from(asset.bounds_max).as_dvec3() - min;
    let extent = span.max_element();
    if !extent.is_finite() || extent <= 0. {
        return None;
    }
    let position = |p| Vec3::from(asset.unpack_point(p).pos).as_dvec3();
    let center = min + 0.5 * span;
    let mut normal = DMat4::ZERO;
    let mut rhs = DVec4::ZERO;
    let mut values = [None; 256];
    let mut levels = 0;
    for (&p, &[j, w]) in asset.points.iter().zip(&skin.influences) {
        let [a, b, c, d] = w.to_le_bytes();
        if j.to_le_bytes() != [0, 1, 0, 0] || c != 0 || d != 0 || u16::from(a) + u16::from(b) != 255
        {
            return None;
        }
        if b == 0 || b == 255 {
            continue;
        }
        // Invert smoothstep. Near saturation quantization is amplified, so
        // weight each observation by the squared local slope.
        let t = *values[b as usize].get_or_insert_with(|| {
            levels += 1;
            0.5 - ((1. - 2. * f64::from(b) / 255.).asin() / 3.).sin()
        });
        let slope = 6. * t * (1. - t);
        let v = ((position(p) - center) / extent).extend(1.) * slope;
        normal += DMat4::from_cols(v * v.x, v * v.y, v * v.z, v * v.w);
        rhs += v * (t * slope);
    }
    // Four distinct levels give evidence beyond a single affine fit on
    // a line. For a planar patch leave the unobserved direction at zero.
    if levels < 4 {
        return None;
    }
    let ridge = normal.w_axis.w * 1e-10;
    normal += DMat4::from_diagonal(DVec4::new(ridge, ridge, ridge, 0.));
    let solution = normal.inverse() * rhs;
    let axis = solution.truncate() / extent;
    let field = axis.extend(solution.w - axis.dot(center)).as_vec4();
    if !field.is_finite() {
        return None;
    }
    for (&p, &[_, w]) in asset.points.iter().zip(&skin.influences) {
        let t = field.dot(position(p).as_vec3().extend(1.)).clamp(0., 1.);
        let expected = t * t * (3. - 2. * t);
        // Reject non-ramp skins if any weight disagrees by more than one
        // stored code. The fallback is the existing affine tangent.
        if (expected * 255. - f32::from(w.to_le_bytes()[1])).abs() > 1. {
            return None;
        }
    }
    Some(field)
}

pub(crate) fn from_asset(asset: &SurfelAsset) -> Vec4 {
    fit(asset).unwrap_or(Vec4::ZERO)
}
