//! Windows shell preferences and the native rendering of client/mark.svg.
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
use tao::{dpi::LogicalSize, window::Icon};

type Size = LogicalSize<u32>;
const INITIAL: Size = Size::new(1330, 900);
const MINIMUM: Size = Size::new(420, 460);

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    width: u32,
    height: u32,
    pub maximized: bool,
}

fn sensible(size: Size) -> bool {
    (MINIMUM.width..=32768).contains(&size.width) && (MINIMUM.height..=32768).contains(&size.height)
}

impl Placement {
    pub fn load(path: &Path) -> Self {
        let read = || {
            let meta = path.symlink_metadata().ok()?;
            if !meta.is_file() || !crate::direct_entry(&meta) || meta.len() > 256 {
                return None;
            }
            serde_json::from_slice::<Self>(&fs::read(path).ok()?).ok()
        };
        read()
            .filter(|p| sensible(Size::new(p.width, p.height)))
            .unwrap_or(Self {
                width: INITIAL.width,
                height: INITIAL.height,
                maximized: false,
            })
    }

    pub fn sizes(self, screen: Option<Size>) -> (Size, Size) {
        // Tao reports the full display. Reserve room for borders, caption and
        // taskbar. Even the normal minimum may exceed a small high-DPI screen.
        let limit = screen
            .filter(|s| s.width > 32 && s.height > 96)
            .map_or(INITIAL, |s| Size::new(s.width - 32, s.height - 96));
        let fit = |s: Size| Size::new(s.width.min(limit.width), s.height.min(limit.height));
        (fit(Size::new(self.width, self.height)), fit(MINIMUM))
    }

    // Remember the normal size separately so Restore never opens a window
    // with the maximized client area's dimensions.
    pub fn record(&mut self, size: Size, maximized: bool) {
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.maximized = maximized;
        if !maximized && sensible(size) {
            self.width = size.width;
            self.height = size.height;
        }
    }

    pub fn save(self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent().filter(|p| p.is_absolute()) {
            // WebView2 may use a separate user data directory.
            fs::create_dir_all(dir)?;
            if crate::direct_entry(&dir.symlink_metadata()?) {
                let mut temp = tempfile::NamedTempFile::new_in(dir)?;
                serde_json::to_writer(&mut temp, &self)?;
                temp.persist(path)?;
            }
        }
        Ok(())
    }
}

// Both leaves and the bookmark are symmetric about x = 20 in the SVG.
// Sample one half using the line segments of the original 40-unit drawing.
fn mark(x: f32, y: f32) -> Option<[u32; 3]> {
    let x = x.min(40. - x);
    let dx = (10. - x).max(0.);
    let dy = ((y - 20.).abs() - 10.).max(0.);
    if dx * dx + dy * dy > 100. {
        return None;
    }
    if x >= 6.
        && y >= 11. + (x - 6.) * 4.5 / 11.
        && y <= 25. + (x - 6.) * 7.5 / 13.
        && x <= 17. + (y - 15.5) * 2. / 17.
    {
        return Some([255, 255, 255]);
    }
    if x >= 12. && y >= 6. + (x - 12.) * 3.3 / 8. && y <= 6. + (x - 12.) * 7. / 8. {
        return Some([202, 198, 255]);
    }
    Some([91, 71, 214])
}

fn rgba(side: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    // A 4 × 4 grid per pixel gives smooth edges and straight alpha.
    let coord = |i: u32| (i as f32 + 0.5) * 10. / side as f32;
    for y in 0..side {
        for x in 0..side {
            let mut rgb = [0; 3];
            let mut samples = 0;
            for i in 0..16 {
                if let Some(color) = mark(coord(4 * x + i % 4), coord(4 * y + i / 4)) {
                    for (sum, channel) in rgb.iter_mut().zip(color) {
                        *sum += channel;
                    }
                    samples += 1;
                }
            }
            pixels.extend(rgb.map(|v| ((v + samples / 2) / samples.max(1)) as u8));
            pixels.push(((samples * 255 + 8) / 16) as u8);
        }
    }
    pixels
}

pub fn icon(side: u32) -> Option<Icon> {
    Icon::from_rgba(rgba(side), side, side).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_size_survives_maximize_and_minimize() -> anyhow::Result<()> {
        let profile = tempfile::tempdir()?;
        let path = profile.path().join("Logophage/window.json");
        let mut state = Placement::load(&path);
        let desktop = Some(Size::new(1920, 1080));
        assert_eq!(state.sizes(desktop), (INITIAL, MINIMUM));
        let normal = Size::new(960, 670);
        state.record(normal, false);
        state.record(Size::new(1920, 1008), true);
        state.record(Size::new(0, 0), false);
        state.save(&path)?;
        assert_eq!(Placement::load(&path), state);
        assert_eq!(state.sizes(desktop).0, normal);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path)?)?,
            serde_json::json!({"width":960,"height":670,"maximized":true})
        );
        state.record(normal, false);
        state.save(&path)?;
        assert!(!Placement::load(&path).maximized);
        assert_eq!(fs::read_dir(profile.path())?.count(), 1);
        Ok(())
    }

    #[test]
    fn invalid_preferences_and_small_screens_have_safe_defaults() -> anyhow::Result<()> {
        let profile = tempfile::tempdir()?;
        let path = profile.path().join("window.json");
        let initial = Placement::load(&path);
        for bad in [
            "{",
            r#"{"width":0,"height":0,"maximized":true}"#,
            r#"{"width":4294967295,"height":640,"maximized":true}"#,
        ] {
            fs::write(&path, bad)?;
            assert_eq!(Placement::load(&path), initial);
        }
        assert_eq!(initial.sizes(None), (INITIAL, MINIMUM));
        let screen = tao::dpi::PhysicalSize::new(1920, 1080).to_logical(1.5);
        assert_eq!(initial.sizes(Some(screen)), (Size::new(1248, 624), MINIMUM));
        let (size, minimum) = initial.sizes(Some(Size::new(400, 480)));
        assert_eq!(size, minimum);
        assert!(size.width < 400 && size.height < 480);
        let mut small = initial;
        small.record(size, true);
        assert!(small.maximized);
        small.record(size, false);
        assert_eq!(small, initial);
        Ok(())
    }

    #[test]
    fn mark_has_two_symmetric_leaves_a_bookmark_and_smooth_corners() {
        for side in [32, 64] {
            let pixels = rgba(side);
            let side = side as usize;
            let pixel = |x: usize, y: usize| &pixels[(y * side + x) * 4..][..4];
            assert_eq!(pixels.len(), side * side * 4);
            assert_eq!(pixel(0, 0), [0; 4]);
            assert_eq!(pixel(side / 2, side / 2), [91, 71, 214, 255]);
            assert_eq!(pixel(side / 4, side / 2), [255, 255, 255, 255]);
            assert_eq!(pixel(side / 2, side / 4), [202, 198, 255, 255]);
            assert!(pixels.chunks_exact(4).any(|p| (1..255).contains(&p[3])));
            for y in 0..side {
                for x in 0..side / 2 {
                    assert_eq!(pixel(x, y), pixel(side - 1 - x, y));
                }
            }
        }
    }
}
