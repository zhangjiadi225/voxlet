use image::RgbaImage;
use serde_json::{json, Value};

#[derive(Default)]
pub(super) struct Metrics {
    square_error: f64,
    samples: u64,
    ssim_sum: f64,
    windows: u64,
    max_err: u8,
}

impl Metrics {
    /// PSNR over all RGBA samples. SSIM is the mean of channel-wise local
    /// similarities on 8x8 windows (including partial windows at image edges).
    pub fn compare(&mut self, source: &RgbaImage, reconstructed: &RgbaImage) {
        let (w, h) = source.dimensions();
        assert_eq!((w, h), reconstructed.dimensions());
        for y in (0..h).step_by(8) {
            for x in (0..w).step_by(8) {
                let mut sums = [[0.; 5]; 4];
                let mut count = 0.;
                for row in y..(y + 8).min(h) {
                    for col in x..(x + 8).min(w) {
                        let a = source.get_pixel(col, row);
                        let b = reconstructed.get_pixel(col, row);
                        count += 1.;
                        for channel in 0..4 {
                            let error = a[channel].abs_diff(b[channel]);
                            self.max_err = self.max_err.max(error);
                            self.square_error += f64::from(error).powi(2);
                            let (a, b) = (f64::from(a[channel]), f64::from(b[channel]));
                            let s = &mut sums[channel];
                            s[0] += a;
                            s[1] += b;
                            s[2] += a * a;
                            s[3] += b * b;
                            s[4] += a * b;
                        }
                    }
                }
                for s in sums {
                    let [a, b, aa, bb, ab] = s.map(|v| v / count);
                    let (c1, c2) = (2.55f64.powi(2), 7.65f64.powi(2));
                    let structure = (2. * (ab - a * b) + c2) / ((aa - a * a) + (bb - b * b) + c2);
                    self.ssim_sum += ((2. * a * b + c1) / (a * a + b * b + c1)) * structure;
                    self.windows += 1;
                }
            }
        }
        self.samples += source.len() as u64;
    }

    pub fn summary(&self) -> Value {
        let psnr = if self.square_error == 0. {
            // JSON does not have a numeric infinity.
            json!("Infinity")
        } else {
            json!(10. * (255_f64.powi(2) * self.samples as f64 / self.square_error).log10())
        };
        json!({"psnr_db":psnr,"ssim":self.ssim_sum/self.windows as f64,
            "max_channel_err":self.max_err,"channels":"rgba","ssim_window":8})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    #[test]
    fn exact_and_known_difference_metrics() {
        let a = RgbaImage::new(9, 7);
        let b = RgbaImage::from_pixel(9, 7, Rgba([255; 4]));
        let mut stats = Metrics::default();
        stats.compare(&a, &a);
        assert_eq!(stats.summary()["psnr_db"], "Infinity");
        assert_eq!(stats.summary()["ssim"], 1.);
        let mut stats = Metrics::default();
        stats.compare(&a, &b);
        let result = stats.summary();
        assert_eq!(result["max_channel_err"], 255);
        assert_eq!(result["psnr_db"], 0.);
        assert!((result["ssim"].as_f64().unwrap() - 1. / 10001.).abs() < 1e-10);
    }
}
