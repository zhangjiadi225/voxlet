mod dissect;
mod layers;
use image::RgbaImage;
pub use layers::{IdentityImport, LayerImport, LayerInput, MaskChannel, Segment, SourceLayer};

#[cfg(test)]
mod tests;

pub use dissect::{dissect_hd_image, HdImageOptions};

/// Callers check dimensions against the appropriate sheet or layer budget first.
pub(super) fn decode_hex([w, h]: [u32; 2], rgba: &str) -> Result<RgbaImage, String> {
    if rgba.len() != w as usize * h as usize * 8 || !rgba.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err("expected eight hexadecimal RGBA digits per pixel".into());
    }
    let mut image = RgbaImage::new(w, h);
    for (i, px) in image.pixels_mut().enumerate() {
        px.0 = super::sprite::parse_hex_rgba(&rgba[8 * i..8 * i + 8])?;
    }
    Ok(image)
}
