use tauri::{PhysicalPosition, Window};

// Keep the actual webview inside the current work area. Only the drawing
// crosses the screen edge. No full-screen input surface or global mouse API.
struct Area {
    origin: PhysicalPosition<i32>,
    width: u32,
    height: u32,
    dx: i32,
    dy: i32,
    scale: f64,
    current: PhysicalPosition<i32>,
}

impl Area {
    fn read(window: &Window) -> Result<Self, String> {
        let monitor = window
            .current_monitor()
            .map_err(|e| e.to_string())?
            .ok_or("No monitor")?;
        let area = monitor.work_area();
        let size = window.outer_size().map_err(|e| e.to_string())?;
        Ok(Self {
            origin: area.position,
            width: area.size.width,
            height: area.size.height,
            dx: area.size.width.saturating_sub(size.width) as i32,
            dy: area.size.height.saturating_sub(size.height) as i32,
            scale: window.scale_factor().map_err(|e| e.to_string())?,
            current: window.outer_position().map_err(|e| e.to_string())?,
        })
    }

    fn center(&self) -> [f64; 2] {
        [
            (f64::from(self.current.x - self.origin.x) - f64::from(self.dx) / 2.) / self.scale,
            (f64::from(self.current.y - self.origin.y) - f64::from(self.dy) / 2.) / self.scale,
        ]
    }

    fn target(&self, x: f64, y: f64) -> PhysicalPosition<i32> {
        let offset = |v: f64, span: i32| {
            ((v * self.scale + f64::from(span) / 2.).round() as i32).clamp(0, span)
        };
        PhysicalPosition::new(
            self.origin.x + offset(x, self.dx),
            self.origin.y + offset(y, self.dy),
        )
    }
}

#[tauri::command]
pub fn visitor_space(window: Window) -> Result<[f64; 4], String> {
    let area = Area::read(&window)?;
    let [x, y] = area.center();
    Ok([
        f64::from(area.width) / area.scale,
        f64::from(area.height) / area.scale,
        x,
        y,
    ])
}

#[tauri::command]
pub fn move_visitor(window: Window, from: [f64; 2], to: [f64; 2]) -> Result<bool, String> {
    let area = Area::read(&window)?;
    // Discard a delayed frame if a drag, resize, display change or tray
    // recall has already moved the window since that frame was planned.
    if area
        .center()
        .iter()
        .zip(from)
        .any(|(v, p)| (v - p).abs() > 1.5)
    {
        return Ok(false);
    }
    let next = area.target(to[0], to[1]);
    if next != area.current {
        window.set_position(next).map_err(|e| e.to_string())?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_area_bounds_and_retina_roundtrip() {
        let mut area = Area {
            origin: PhysicalPosition::new(-3024, 52),
            width: 3024,
            height: 1880,
            dx: 2064,
            dy: 920,
            scale: 2.,
            current: PhysicalPosition::new(-1992, 512),
        };
        assert_eq!(area.center(), [0., 0.]);
        area.current = area.target(-3000., 3000.);
        assert_eq!(area.current, PhysicalPosition::new(-3024, 972));
        assert_eq!(area.center(), [-516., 230.]);
        area.current = area.target(123.5, -51.);
        assert_eq!(area.center(), [123.5, -51.]);
    }
}
