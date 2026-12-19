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
}

impl Layout {
    pub fn sections(&self) -> [Rect; 8] {
        [self.header, self.bridge, self.left, self.mid_top, self.mid_bottom,
         self.right_top, self.right_mid, self.right_bottom]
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
        // No footer status bar (Shawn: "this stuff at the bottom
        // isn't necessary" — it duplicated the bridge INPUT LEVEL
        // indicator). Reclaimed height goes to the bridge (+18, so
        // GR strip + LUFS history fit) and the main sections.
        header: r(10.0, 10.0, 1360.0, 36.0),
        bridge: r(10.0, 52.0, 1360.0, 176.0),
        manual: r(10.0, 52.0, 1360.0, 838.0),
        left: r(10.0, 236.0, 520.0, 654.0),
        mid_top: r(540.0, 236.0, 460.0, 352.0),
        mid_bottom: r(540.0, 596.0, 460.0, 294.0),
        right_top: r(1010.0, 236.0, 360.0, 230.0),
        right_mid: r(1010.0, 474.0, 360.0, 188.0),
        right_bottom: r(1010.0, 670.0, 360.0, 220.0),
    }
}

/// ---- Content budgets (design space) ----
/// Section rects fitting is not enough: inner content must fit too
/// (v0.2.2 screenshot: High band, Drive, Ceiling, 5 EQ faders clipped
/// because content exceeded section widths). Editor uses these same
/// constants; tests assert needed <= available for every section.
pub const ITEM_SPACING: f32 = 6.0;
/// Left section vertical content (design px). Sized so the section
/// FILLS its 640px rect: 165/205 left a dead void below the faders
/// (Shawn's 2026-12-16 screenshot, "bottom left still look a bit
/// wonky"); 195/235 brings content to ~634/640 with the caption
/// anchored at the section bottom.
pub const LEFT_GRAPH_H: f32 = 244.0; // fader row removed (Shawn): graph reclaims the space
pub const SECTION_PAD: f32 = 24.0; // left+right inner margin
/// Interstellar Auto hero switch width (design px). 212 clipped
/// "INTERSTELLAR AUTO" in Orbitron and crowded the planet lever
/// into the label (Shawn screenshot); 300 leaves ~232px of clear
/// text area beside the planet + orbit ring.
pub const HERO_SWITCH_W: f32 = 300.0;
pub const SEPARATOR_W: f32 = 12.0;
pub const fn knob_cell(size: f32) -> f32 { size + 26.0 }

pub struct Budget { pub name: &'static str, pub needed: f32, pub available: f32 }

pub fn content_budgets() -> [Budget; 16] {
    let l = compute(DESIGN_W, DESIGN_H);
    let inner = |r: Rect| r.w - SECTION_PAD;
    [
        // Bridge: readout + meters + 3 knobs + buttons + GR strip
        // Bridge width, measured from the actual cells (the old
        // budget undercounted the meter bars 140 vs 190 and the GR
        // strip clipped at the right edge in Shawn's screenshot):
        // readout 128 + input 100 + meters (74 label + 132 bar +
        // 64 value) + 3 knobs + auto column 156 + GR/history 276
        // + 4 separators + item spacing.
        Budget { name: "bridge width", available: inner(l.bridge), needed:
            128.0 + 100.0
            + (74.0 + ITEM_SPACING + 132.0 + ITEM_SPACING + 64.0)
            + 3.0 * knob_cell(50.0) + 156.0 + 276.0
            + 4.0 * SEPARATOR_W + 9.0 * ITEM_SPACING },
        // Bridge height: title + GR label + GR cells + history
        // label + history graph must fit the 176px bridge.
        Budget { name: "bridge height", available: l.bridge.h, needed:
            18.0 + 4.0 + 12.0 + 72.0 + ITEM_SPACING + 12.0 + 32.0 + 18.0 },
        // Left: widest of (Amount knob + band-gain readouts),
        // (Load reference + A/B toggle), and (Interstellar Auto
        // hero switch + description beside it ~170)
        Budget { name: "left width", available: inner(l.left), needed:
            (knob_cell(64.0) + SEPARATOR_W + 4.0 * 76.0 + 6.0 * ITEM_SPACING)
            .max(132.0 + 150.0 + 2.0 * ITEM_SPACING)
            .max(HERO_SWITCH_W + ITEM_SPACING + 170.0) },
        // Multiband: 4 band cells
        Budget { name: "multiband width", available: inner(l.mid_top), needed:
            4.0 * 100.0 + 3.0 * ITEM_SPACING },
        // Glue knobs row
        Budget { name: "glue width", available: inner(l.mid_bottom), needed:
            4.0 * knob_cell(50.0) + knob_cell(58.0) + 4.0 * ITEM_SPACING },
        // Glue GR row
        Budget { name: "glue GR width", available: inner(l.mid_bottom), needed:
            64.0 + ITEM_SPACING + 280.0 + ITEM_SPACING + 50.0 },
        // Front end: low-cut column + separator + 3 GLow knobs
        Budget { name: "front end width", available: inner(l.right_top), needed:
            78.0 + SEPARATOR_W + (3.0 * knob_cell(44.0) + 2.0 * ITEM_SPACING)
            + 3.0 * ITEM_SPACING },
        // Room: power button + text; settings knobs row below
        Budget { name: "room width", available: inner(l.right_mid), needed:
            84.0 + ITEM_SPACING + 228.0 },
        Budget { name: "room knobs width", available: inner(l.right_mid), needed:
            3.0 * knob_cell(32.0) + 2.0 * ITEM_SPACING },
        Budget { name: "room height", available: l.right_mid.h, needed:
            18.0 + 78.0 + 72.0 + 8.0 },
        // Left height: title + AUTO row + auto-match row + up to
        // two learning progress bars + reference label + graph +
        // selected-node readout + Amount row + caption + margins.
        // Caption must sit fully inside with bottom padding.
        Budget { name: "left height", available: l.left.h, needed:
            18.0 + 34.0 + 16.0 + 28.0 + 2.0 * 28.0 + 20.0 + LEFT_GRAPH_H + 20.0
            + 24.0 + 104.0 + 18.0 + 8.0 * ITEM_SPACING + 12.0 },
        // Header: orbit + title + version + Advisor/Manual
        // + preset browser (combo 248) + save/delete
        // (big AUTO switch moved to Reference Match, Shawn)
        Budget { name: "header width", available: l.header.w, needed:
            34.0 + 238.0 + 44.0 + 74.0 + 84.0 + SEPARATOR_W
            + 34.0 + 178.0 + 34.0 + 104.0 + 62.0 + 96.0 + 76.0
            + 158.0 + 16.0 * ITEM_SPACING }, // + Reality Shift Mode toggle
        // Section titles (clever Reality Shift song-title names,
        // Shawn — meaning first, watch length): longest title per
        // column at ~7.6px/char (12pt strong uppercase) + tick.
        // Right column is narrowest: "05 · Moonlight Room
        // Corrector" = 30 chars; section_at also shrinks header
        // font (measured) to fit, never clip/wrap.
        Budget { name: "section titles", available: inner(l.right_top), needed:
            30.0 * 7.6 + 12.0 },
        // App buttons rows: Check + Reinstall always renders;
        // when an update is offered, Update now + Dismiss +
        // Manual is its own row above it, and Screenshot shares
        // the Codec preview + Master report row, so the banner
        // adds no height.
        Budget { name: "app width", available: inner(l.right_bottom), needed:
            (132.0 + ITEM_SPACING + 142.0)
                .max(96.0 + ITEM_SPACING + 72.0 + ITEM_SPACING + 64.0)
                .max(112.0 + ITEM_SPACING + 112.0 + ITEM_SPACING + 88.0) },
        // App height: header + 4 button rows (update offer,
        // Check/Reinstall, Codec/report/Screenshot, Album)
        // + status + hint
        // (Shawn screenshot: hint clipped at panel edge at 188).
        Budget { name: "app height", available: l.right_bottom.h, needed:
            24.0 + 4.0 * 28.0 + 3.0 * 6.0 + 8.0 + 16.0 + 4.0 + 13.0 + 22.0 },
        Budget { name: "front end height", available: l.right_top.h, needed:
            24.0 + 96.0 + 4.0 + 74.0 + 22.0 },
    ]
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
    fn section_content_fits_inside_sections() {
        for b in content_budgets() {
            assert!(b.needed <= b.available,
                "{}: content {:.0}px exceeds section inner {:.0}px",
                b.name, b.needed, b.available);
        }
    }

    #[test]
    fn left_section_fills_its_rect_no_dead_void() {
        // Fitting is not enough: content must also FILL the section
        // (2026-12-16 screenshot: void below the EQ faders).
        let b = content_budgets().into_iter()
            .find(|b| b.name == "left height").unwrap();
        assert!(b.needed >= b.available * 0.95,
            "left height: content {:.0}px leaves a void in {:.0}px section",
            b.needed, b.available);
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
