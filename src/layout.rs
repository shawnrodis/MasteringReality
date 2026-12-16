//! Pure layout math for the editor. Every section rect is derived
//! from the ACTUAL window size at runtime (proportions of the design
//! size), never from assumed pixels — v0.2.0/v0.2.1 broke because the
//! real window was smaller than the assumed 1380x900 and absolute
//! rects overflowed/overlapped. Headlessly unit-tested below.

pub const DESIGN_W: f32 = 1380.0;
pub const DESIGN_H: f32 = 900.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.right() && other.x < self.right()
            && self.y < other.bottom() && other.y < self.bottom()
    }
    pub fn inside(&self, w: f32, h: f32) -> bool {
        self.x >= 0.0 && self.y >= 0.0
            && self.right() <= w + 0.01 && self.bottom() <= h + 0.01
            && self.w > 0.0 && self.h > 0.0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// Uniform scale vs design size (for egui zoom factor).
    pub scale: f32,
    pub header: Rect,
    pub bridge: Rect,
    pub manual: Rect,
    pub left: Rect,
    pub mid_top: Rect,
    pub mid_bottom: Rect,
    pub right_top: Rect,
    pub right_mid: Rect,
    pub right_bottom: Rect,
    pub footer: Rect,
}

impl Layout {
    pub fn sections(&self) -> [Rect; 9] {
        [self.header, self.bridge, self.left, self.mid_top, self.mid_bottom,
         self.right_top, self.right_mid, self.right_bottom, self.footer]
    }
}

/// Design-space rect (1380x900, 10px margin) scaled proportionally to
/// the real window. Independent x/y factors make sections tile the
/// window exactly at any size; `scale` (the min) drives zoom so
/// inner content shrinks uniformly instead of overflowing.
pub fn compute(win_w: f32, win_h: f32) -> Layout {
    let fx = win_w / DESIGN_W;
    let fy = win_h / DESIGN_H;
    let r = |x: f32, y: f32, w: f32, h: f32| Rect {
        x: x * fx, y: y * fy, w: w * fx, h: h * fy,
    };
    // Design coords include the 10px outer margin.
    Layout {
        scale: fx.min(fy),
        header: r(10.0, 10.0, 1360.0, 36.0),
        bridge: r(10.0, 52.0, 1360.0, 158.0),
        manual: r(10.0, 52.0, 1360.0, 820.0),
        left: r(10.0, 218.0, 520.0, 640.0),
        mid_top: r(540.0, 218.0, 460.0, 330.0),
        mid_bottom: r(540.0, 556.0, 460.0, 302.0),
        right_top: r(1010.0, 218.0, 360.0, 254.0),
        right_mid: r(1010.0, 480.0, 360.0, 170.0),
        right_bottom: r(1010.0, 658.0, 360.0, 200.0),
        footer: r(10.0, 864.0, 1360.0, 22.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_and_never_overlaps_at_any_window_size() {
        for (w, h) in [(1280.0, 800.0), (1380.0, 900.0), (1024.0, 700.0),
                       (1600.0, 1000.0), (1280.0, 860.0), (900.0, 600.0),
                       (1920.0, 1080.0), (1100.0, 900.0),
                       (2560.0, 1440.0), (3840.0, 2160.0)] {
            let layout = compute(w, h);
            let sections = layout.sections();
            for (i, s) in sections.iter().enumerate() {
                assert!(s.inside(w, h),
                    "section {i} {s:?} outside {w}x{h}");
                for (j, other) in sections.iter().enumerate() {
                    if i != j {
                        assert!(!s.overlaps(other),
                            "sections {i} and {j} overlap at {w}x{h}: {s:?} vs {other:?}");
                    }
                }
            }
            assert!(layout.manual.inside(w, h), "manual outside {w}x{h}");
            assert!(layout.scale > 0.0);
        }
    }

    #[test]
    fn scale_shrinks_for_smaller_windows() {
        assert!(compute(1280.0, 800.0).scale < 1.0);
        assert!((compute(1380.0, 900.0).scale - 1.0).abs() < 0.001);
        assert!(compute(1600.0, 1000.0).scale > 1.0);
        // 2K and 4K: scale must reach the fit values the editor's
        // zoom clamp (max 2.6) allows, so the UI fills the window.
        assert!((compute(2560.0, 1440.0).scale - 1.6).abs() < 0.01);
        assert!((compute(3840.0, 2160.0).scale - 2.4).abs() < 0.01);
    }
}
