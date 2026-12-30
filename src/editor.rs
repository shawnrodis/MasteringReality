//! Space-themed egui editor, runtime-scaled layout (2K/4K patched) (no scrolling): custom rotary knobs,
//! parametric EQ graph, meter bridge, designed two-column layout.
//! Deep-space dark, starfield, nebula purple/violet accents.

use crate::analysis::{load_reference, suggest_comp, suggest_comp_ref, suggest_eq, BandStats, EQ_BANDS, EQ_FREQS};
use crate::layout;
use crate::{diag, updater, MasteringParams, Shared, VERSION};
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui};
use std::sync::{Arc, Mutex};

// Hardware-console palette: deep-space-tinted charcoal/graphite, ONE
// clear ion-blue accent (Shawn, 2026-12-16: blue, "not quite purple",
// a bit more space touch — distinctly blue, no violet/AI-purple).
const SPACE_BG: egui::Color32 = egui::Color32::from_rgb(11, 16, 26);
const PANEL_TOP: egui::Color32 = egui::Color32::from_rgb(27, 34, 48);
const PANEL_BOT: egui::Color32 = egui::Color32::from_rgb(17, 22, 33);
const STAR: egui::Color32 = egui::Color32::from_rgb(232, 233, 235);
const MUTED: egui::Color32 = egui::Color32::from_rgb(150, 154, 160);
const PINK: egui::Color32 = egui::Color32::from_rgb(205, 95, 80); // muted red
const GREEN: egui::Color32 = egui::Color32::from_rgb(74, 199, 120);
const AMBER: egui::Color32 = egui::Color32::from_rgb(230, 170, 60);

// ---- Mode-aware palette (Shawn, 2026-12-16: "Base the normal
// mode aesthetic on ozone 12 advanced") ----
// Reality Shift Mode: ion blue on deep-space charcoal (unchanged).
// Normal mode: Ozone 12 Advanced-inspired professional look —
// dark neutral charcoal modules, restrained teal/cyan accent,
// clean sans, subtle dividers. Inspired by, no assets copied.
thread_local! {
    static RS_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}
fn rs() -> bool { RS_MODE.with(|c| c.get()) }
fn set_rs_mode(on: bool) { RS_MODE.with(|c| c.set(on)); }
/// The big auto switch name per mode (Shawn: "Interstellar Auto"
/// must never leak into normal mode — normal is Full Auto).
fn auto_name_for(rs_mode: bool) -> &'static str {
    if rs_mode { "Interstellar Auto" } else { "Full Auto" }
}
fn auto_name() -> &'static str { auto_name_for(rs()) }
/// Mode-aware manual text: clever names only in Reality Shift Mode.
fn manual_text(body: &str, rs_mode: bool) -> String {
    if rs_mode { body.to_string() }
    else { body.replace("Interstellar Auto", "Full Auto") }
}
/// Screenshot-set sequencing (Shawn: all three files showed the
/// Advisor). Stage -> (filename, advisor_open, manual_open).
/// Pixels are grabbed synchronously BEFORE advancing the stage;
/// only PNG encode/write runs off-thread.
fn shot_stage_view(stage: u8) -> Option<(&'static str, bool, bool)> {
    match stage {
        1 => Some(("mastering-reality.png", false, false)),
        2 => Some(("mastering-reality-advisor.png", true, false)),
        3 => Some(("mastering-reality-manual.png", false, true)),
        _ => None,
    }
}
/// A stage may capture only after the overlay has actually
/// repainted: enough wall time AND enough frames drawn in
/// that stage (a slow/blocked repaint must not capture the
/// previous view).
fn shot_ready(elapsed_s: f64, frames_in_stage: u32) -> bool {
    elapsed_s >= 0.45 && frames_in_stage >= 3
}
/// Primary accent: ion blue (RS) / Ozone teal-cyan (normal).
fn accent() -> egui::Color32 {
    if rs() { egui::Color32::from_rgb(82, 172, 255) } else { egui::Color32::from_rgb(0, 194, 200) }
}
fn accent_light() -> egui::Color32 {
    if rs() { egui::Color32::from_rgb(140, 200, 255) } else { egui::Color32::from_rgb(110, 231, 224) }
}
fn steel() -> egui::Color32 {
    if rs() { egui::Color32::from_rgb(130, 165, 185) } else { egui::Color32::from_rgb(120, 165, 170) }
}
fn track() -> egui::Color32 {
    if rs() { egui::Color32::from_rgb(44, 54, 72) } else { egui::Color32::from_rgb(46, 51, 56) }
}
fn panel_fill() -> egui::Color32 {
    if rs() { egui::Color32::TRANSPARENT }
    else { egui::Color32::from_rgb(30, 33, 37) }
}
fn panel_border() -> egui::Color32 {
    if rs() { egui::Color32::from_rgb(82, 172, 255).gamma_multiply(0.55) }
    else { egui::Color32::from_rgb(52, 58, 64) }
}
fn bg() -> egui::Color32 {
    if rs() { SPACE_BG } else { egui::Color32::from_rgb(19, 20, 22) }
}

/// Register Orbitron (SIL OFL 1.1, embedded) for the title only —
/// segmented sci-fi lettering like the Reality Shift artwork
/// (Shawn). Body UI stays clean neutral sans.
fn register_title_font(ctx: &egui::Context) {
    let id = egui::Id::new("mr_orbitron_registered_pass");
    if ctx.data(|d| d.get_temp::<u64>(id)).is_some() { return; }
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("orbitron".to_owned(),
        egui::FontData::from_static(
            include_bytes!("../assets/Orbitron.ttf")).into());
    fonts.families.insert(egui::FontFamily::Name("orbitron".into()),
        vec!["orbitron".to_owned()]);
    ctx.set_fonts(fonts);
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(id, pass));
}

/// Title font, safe on the very first frame. CRASH FIX (2026-12-16,
/// seventh patch crashed standalone + VST3 on open): egui's
/// set_fonts only activates at the START OF THE NEXT PASS, and
/// epaint panics ("FontFamily::Name(\"orbitron\") is not bound to
/// any fonts") if the family is used before then. Registering and
/// using Orbitron in the same first frame therefore panicked
/// immediately. Only use the family once it is actually bound;
/// fall back to proportional for that first frame.
fn title_font_id(ctx: &egui::Context) -> egui::FontId { title_font_id_themed(ctx, true) }
fn title_font_id_themed(ctx: &egui::Context, space_theme: bool) -> egui::FontId {
    if !space_theme { return egui::FontId::proportional(20.0); }
    // Bound only from the pass AFTER registration (set_fonts
    // activates at the start of the next pass).
    let registered_pass = ctx.data(|d| {
        d.get_temp::<u64>(egui::Id::new("mr_orbitron_registered_pass"))
    });
    let bound = registered_pass
        .map(|p| ctx.cumulative_pass_nr() > p)
        .unwrap_or(false);
    if bound {
        egui::FontId::new(20.0, egui::FontFamily::Name("orbitron".into()))
    } else {
        egui::FontId::proportional(20.0)
    }
}

fn starfield(ui: &egui::Ui, space_theme: bool) {
    let rect = ui.ctx().screen_rect();
    let mut painter = ui.ctx().layer_painter(egui::LayerId::background());
    // Keep decoration clear of the window edges (Shawn: clipped
    // dashes along the very bottom in both modes).
    painter.set_clip_rect(rect.shrink(2.0));
    // Normal mode: clean charcoal pro look, no decoration.
    // Reality Shift Mode: deep space + nebula glow + starfield.
    painter.rect_filled(rect, 0.0,
        if space_theme { SPACE_BG } else { egui::Color32::from_rgb(19, 20, 22) });
    if !space_theme { return; }
    // Richer nebula (Shawn: RS theme should pop more) — layered
    // glows, still behind panels so readability holds.
    // Violet nebula accents mixed with ion blue, reflecting
    // the Reality Shift album-cover theme (Shawn) — tasteful
    // glows behind panels, not a purple wash. Normal mode
    // never reaches here.
    // Album palette (Anomalies of Creation): deep violet
    // nebula, amber eclipse corona, magenta banner nebula.
    let violet = egui::Color32::from_rgb(139, 92, 246);
    let violet_deep = egui::Color32::from_rgb(88, 28, 160);
    let corona = egui::Color32::from_rgb(245, 158, 11);
    let magenta = egui::Color32::from_rgb(217, 70, 160);
    for (fx, fy, r, c, a) in [(0.18, 0.22, 300.0, violet, 0.10),
                              (0.82, 0.75, 360.0, accent_light(), 0.08),
                              (0.65, 0.15, 220.0, violet_deep, 0.09),
                              (0.45, 0.85, 260.0, corona, 0.05),
                              (0.92, 0.18, 180.0, violet, 0.08)] {
        painter.circle_filled(
            egui::pos2(rect.left() + rect.width() * fx,
                       rect.top() + rect.height() * fy),
            r, c.gamma_multiply(a));
        painter.circle_filled(
            egui::pos2(rect.left() + rect.width() * fx,
                       rect.top() + rect.height() * fy),
            r * 0.45, c.gamma_multiply(a * 0.9));
    }
    let mut seed = 0x2545F491u32;
    for _ in 0..700 {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let x = rect.left() + (seed % 10000) as f32 / 10000.0 * rect.width();
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let y = rect.top() + (seed % 10000) as f32 / 10000.0 * rect.height();
        let r = 0.5 + (seed % 10) as f32 / 9.0;
        painter.circle_filled(egui::pos2(x, y), r,
            if seed % 13 == 0 { magenta.gamma_multiply(0.8) }
            else if seed % 11 == 0 { violet.gamma_multiply(0.85) }
            else if seed % 7 == 0 { accent_light().gamma_multiply(0.8) }
            else { STAR.gamma_multiply(0.55) });
    }
    // Space touch: present but restrained starfield, no nebula glows.
}

/// Panel with a subtle vertical gradient, thin nebula border, and a
/// small-caps style header with an accent tick.
fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::none()
        .fill(panel_fill())
        .stroke(egui::Stroke::new(1.0, panel_border()))
        .rounding(if rs() { 12.0 } else { 6.0 })
        .inner_margin(egui::Margin { left: 14, right: 14, top: 10, bottom: 12 });
    let response = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            let (tick, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
            ui.painter().rect_filled(tick, 1.5, accent());
            ui.label(egui::RichText::new(title.to_uppercase())
                .color(STAR).strong().size(12.0));
        });
        ui.add_space(6.0);
        body(ui);
    });
    // Gradient wash behind the content (drawn over bg, under widgets is
    // not possible post-hoc, so use a translucent top sheen instead).
    let rect = response.response.rect;
    let painter = ui.painter();
    let mut sheen = rect;
    sheen.set_height(rect.height() * 0.45);
    painter.rect_filled(sheen, 12.0, PANEL_TOP.gamma_multiply(0.10));
    painter.line_segment(
        [egui::pos2(rect.left() + 12.0, rect.top() + 0.5),
         egui::pos2(rect.right() - 12.0, rect.top() + 0.5)],
        egui::Stroke::new(1.0, accent_light().gamma_multiply(0.35)));
    ui.add_space(10.0);
}


/// Section in an exact rect: the v0.2.1 layout is a fixed pixel budget
/// (window 1380x900, no scrolling) so nothing can overflow or overlap.
fn section_at(ui: &mut egui::Ui, rect: egui::Rect, title: &str,
              body: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_at_rect(rect, |ui| {
        ui.set_clip_rect(rect);
        ui.set_min_size(rect.size());
        ui.set_max_size(rect.size());
        let frame = egui::Frame::none()
            .fill(panel_fill())
            .stroke(egui::Stroke::new(1.0, panel_border()))
            .rounding(if rs() { 12.0 } else { 6.0 })
            .inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 10 });
        frame.show(ui, |ui| {
            ui.set_min_size(egui::vec2(rect.width() - 24.0, rect.height() - 18.0));
            ui.set_max_size(egui::vec2(rect.width() - 24.0, rect.height() - 18.0));
            ui.horizontal(|ui| {
                let (tick, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(tick, 1.5, accent());
                // Measured header fit: clever titles must never
                // clip/wrap (Shawn) — shrink font until it fits.
                let text = title.to_uppercase();
                let mut size = 12.0f32;
                while size > 8.0 && ui.painter().layout_no_wrap(
                    text.clone(),
                    egui::FontId::proportional(size), STAR).size().x
                    > rect.width() - 42.0 {
                    size -= 0.5;
                }
                ui.label(egui::RichText::new(text)
                    .color(STAR).strong().size(size));
            });
            if rs() {
                ui.add_space(4.0);
            } else {
                // Ozone-style module header divider.
                // Same 4px total as RS spacing: no layout shift.
                ui.add_space(1.5);
                let (div, _) = ui.allocate_exact_size(
                    egui::vec2(rect.width() - 24.0, 1.0), egui::Sense::hover());
                ui.painter().rect_filled(div, 0.0,
                    egui::Color32::from_rgb(52, 58, 64));
                ui.add_space(1.5);
            }
            body(ui);
        });
    });
}

/// Fixed-size centered cell. NEVER use vertical_centered for control
/// cells inside horizontal layouts: it expands to the available width.
fn cell<R>(ui: &mut egui::Ui, w: f32, h: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(w, h),
        egui::Layout::top_down(egui::Align::Center), body).inner
}

/// Learning progress bar: fills as analysis settles; green
/// DONE / LOCKED at 100% (Shawn: "show a progress bar so I can
/// see when it's done").
fn progress_bar(ui: &mut egui::Ui, label: &str, frac: f32, done: bool,
                width: f32) {
    let f = if done { 1.0 } else { frac.clamp(0.0, 0.99) };
    ui.label(egui::RichText::new(if done {
            format!("{label} DONE / LOCKED")
        } else {
            format!("{label} learning {:.0}%", f * 100.0)
        }).color(if done { GREEN } else { STAR })
        .size(10.5).strong());
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width, 12.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, track());
    if f > 0.0 {
        let mut fill = rect;
        fill.set_right(rect.left() + rect.width() * f);
        painter.rect_filled(fill, 4.0, if done { GREEN } else { accent() });
    }
}

/// Read a learning progress from stored start/stable temps.
fn stored_progress(ctx: &egui::Context, start_key: &str,
                   stable_key: &str, min_secs: f64, analyzed: bool) -> f32 {
    let now = ctx.input(|i| i.time);
    let start = ctx.data(|d| d.get_temp::<f64>(egui::Id::new(start_key)));
    let stable = ctx.data(|d| d.get_temp::<u8>(egui::Id::new(stable_key)))
        .unwrap_or(0);
    match start {
        Some(s) => crate::analysis::learn_progress(now - s, min_secs,
                                                   stable, analyzed),
        None => 0.0,
    }
}

/// Seconds since a stored learn/render start temp, for the
/// transition log line that ends it. Editor thread only.
fn elapsed_since(ctx: &egui::Context, start_key: &str) -> f64 {
    let now = ctx.input(|i| i.time);
    ctx.data(|d| d.get_temp::<f64>(egui::Id::new(start_key)))
        .map(|start| (now - start).max(0.0)).unwrap_or(0.0)
}

/// Per-knob gesture state, persisted across frames in egui temp
/// data (keyed by parameter name). `raw` is the unsnapped
/// normalized position.
#[derive(Clone, Copy, Default)]
struct KnobGesture {
    raw: f32,
    scroll_accum: f32,
    dragging: bool,
    start_norm: f32,
    start_time: f64,
    last_time: f64,
    frames: u32,
    sum_dy: f32,
    max_frame_ms: f64,
}

/// Raw position after a drag frame. Pure for tests: slow drags
/// must accumulate frame over frame (Leveling Reality fix,
/// 2026-12-25) instead of restarting from the snapped value.
fn knob_raw_after_drag(raw: f32, dy: f32, fine: bool) -> f32 {
    let speed = if fine { 0.0008 } else { 0.004 }; // full range / 250 px
    (raw - dy * speed).clamp(0.0, 1.0)
}

/// Knob space: 0..1 across the knob's full 270° sweep.
/// For a detent knob that is the detent range itself
/// (first..last detent), NOT the parameter range — the
/// Target parameter spans -23..-6 but its detents only
/// -19..-9, so mapping by parameter range left the
/// extremes at ~24% / ~82% of the sweep (Shawn's
/// screenshots: -19 at 10 o'clock, -9 at 3 o'clock) with
/// dead travel past both ends. The parameter range is
/// deliberately unchanged so saved DAW automation and
/// presets keep their meaning; only the knob's display
/// and drag space are remapped. Plain knobs: knob space
/// is the parameter's normalized value.
fn detent_space(plain: f32, ds: &[f32]) -> f32 {
    let (lo, hi) = (ds[0], ds[ds.len() - 1]);
    ((plain - lo) / (hi - lo)).clamp(0.0, 1.0)
}

fn detent_plain(raw: f32, ds: &[f32]) -> f32 {
    ds[0] + raw.clamp(0.0, 1.0) * (ds[ds.len() - 1] - ds[0])
}

fn nearest_detent(plain: f32, ds: &[f32]) -> f32 {
    ds.iter().copied()
        .min_by(|a, b| (plain - a).abs()
            .partial_cmp(&(plain - b).abs())
            .unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or(plain)
}

/// Parameter normalized value -> knob space (arc position).
fn knob_space_from_param(param: &FloatParam, norm: f32,
                         detents: Option<&[f32]>) -> f32 {
    match detents {
        Some(ds) => detent_space(param.preview_plain(norm), ds),
        None => norm.clamp(0.0, 1.0),
    }
}

/// Raw knob-space position -> parameter normalized value
/// to set (snapped to the nearest detent where present).
fn knob_param_norm(param: &FloatParam, raw: f32,
                   detents: Option<&[f32]>) -> f32 {
    match detents {
        Some(ds) => param.preview_normalized(
            nearest_detent(detent_plain(raw, ds), ds)),
        None => raw.clamp(0.0, 1.0),
    }
}

/// Arc/pointer position for a raw knob-space position:
/// snapped to the detent it will set, so arc, pointer,
/// ticks and readout always agree. Extremes land exactly
/// on the sweep ends (bottom-left / bottom-right).
fn knob_display_norm(param: &FloatParam, raw: f32,
                     detents: Option<&[f32]>) -> f32 {
    let _ = param;
    match detents {
        Some(ds) => detent_space(
            nearest_detent(detent_plain(raw, ds), ds), ds),
        None => raw.clamp(0.0, 1.0),
    }
}

/// Raw knob-space position after one scroll step: next
/// detent when the knob has detents, else 1/50 of range
/// (Shift = 1/200).
fn knob_scroll_raw(param: &FloatParam, raw: f32, dir: f32,
                   fine: bool, detents: Option<&[f32]>) -> f32 {
    let _ = param;
    match detents {
        Some(ds) => {
            let plain = nearest_detent(detent_plain(raw, ds), ds);
            let idx = ds.iter().position(|d| (*d - plain).abs() < 0.01)
                .unwrap_or(0);
            let next = (idx as i32 + dir as i32)
                .clamp(0, ds.len() as i32 - 1) as usize;
            detent_space(ds[next], ds)
        }
        None => (raw + dir * if fine { 0.005 } else { 0.02 })
            .clamp(0.0, 1.0),
    }
}

/// Rotary knob: drag vertically (Shift = fine), scroll steps
/// (detents where the knob has them), double-click resets.
/// Arc shows value, pointer line, label under, value readout.
///
/// Feel fix (Shawn, 2026-12-27, same as Leveling Reality
/// 2026-12-25): the raw unsnapped position persists across
/// frames in KnobGesture. Before, every frame restarted from
/// param.modulated_normalized_value() — for the Target knob
/// the engine snaps that back to a platform detent each frame,
/// so slow drags never accumulated and the knob fought back
/// until a fast flick. The parameter still receives the
/// snapped value; only the gesture keeps the raw position.
/// One begin/end gesture per drag (was begin+end every frame).
fn knob(ui: &mut egui::Ui, setter: &ParamSetter, param: &FloatParam,
        label: &str, size: f32) {
    knob_inner(ui, setter, param, label, size, None);
}

fn knob_detents(ui: &mut egui::Ui, setter: &ParamSetter,
                param: &FloatParam, label: &str, size: f32,
                detents: &[f32]) {
    knob_inner(ui, setter, param, label, size, Some(detents));
}

fn knob_inner(ui: &mut egui::Ui, setter: &ParamSetter,
              param: &FloatParam, label: &str, size: f32,
              detents: Option<&[f32]>) {
    cell(ui, layout::knob_cell(size), size + 40.0, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(size, size), egui::Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        let gid = egui::Id::new(("mr_knob", param.name()));
        let mut g = ctx.data(|d| d.get_temp::<KnobGesture>(gid))
            .unwrap_or_default();
        if response.hovered() || response.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if response.drag_started() {
            g.start_norm = param.modulated_normalized_value();
            g.raw = knob_space_from_param(param, g.start_norm, detents);
            g.dragging = true;
            g.start_time = now;
            g.last_time = now;
            g.frames = 0;
            g.sum_dy = 0.0;
            g.max_frame_ms = 0.0;
            setter.begin_set_parameter(param);
            diag::log_line(format!(
                "knob {} ({}) drag start: {} scale={:.2}",
                label, param.name(),
                param.normalized_value_to_string(g.start_norm, true),
                ctx.pixels_per_point()));
        }
        if response.dragged() && g.dragging {
            let dy = response.drag_delta().y;
            let fine = ui.input(|i| i.modifiers.shift);
            g.raw = knob_raw_after_drag(g.raw, dy, fine);
            g.frames += 1;
            g.sum_dy += dy;
            let dt_ms = (now - g.last_time) * 1000.0;
            if dt_ms > g.max_frame_ms { g.max_frame_ms = dt_ms; }
            g.last_time = now;
            setter.set_parameter_normalized(param,
                knob_param_norm(param, g.raw, detents));
        }
        if response.drag_stopped() && g.dragging {
            g.dragging = false;
            setter.end_set_parameter(param);
            let dur = (now - g.start_time).max(0.001);
            diag::log_line(format!(
                "knob {} ({}) drag end: {} -> {}, {:.2}s, {} frames, sum_dy={:.0}px, avg frame {:.1}ms, max frame {:.1}ms",
                label, param.name(),
                param.normalized_value_to_string(g.start_norm, true),
                param.normalized_value_to_string(
                    knob_param_norm(param, g.raw, detents), true),
                dur, g.frames, g.sum_dy,
                dur * 1000.0 / g.frames.max(1) as f64, g.max_frame_ms));
        }
        if response.double_clicked() && !g.dragging {
            g.raw = knob_space_from_param(
                param, param.default_normalized_value(), detents);
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(
                param, param.default_normalized_value());
            setter.end_set_parameter(param);
            diag::log_line(format!(
                "knob {} ({}) double-click reset -> {}",
                label, param.name(),
                param.normalized_value_to_string(
                    param.default_normalized_value(), true)));
        }
        if response.hovered() && !g.dragging {
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.0 {
                g.scroll_accum += scroll;
                if g.scroll_accum.abs() >= 24.0 {
                    let dir = g.scroll_accum.signum();
                    g.scroll_accum = 0.0;
                    // Start from the live value, not a stale raw
                    // (preset/auto may have moved it since).
                    let base = knob_space_from_param(
                        param, param.modulated_normalized_value(),
                        detents);
                    let fine = ui.input(|i| i.modifiers.shift);
                    g.raw = knob_scroll_raw(param, base, dir, fine, detents);
                    setter.begin_set_parameter(param);
                    setter.set_parameter_normalized(param,
                        knob_param_norm(param, g.raw, detents));
                    setter.end_set_parameter(param);
                    diag::log_line(format!(
                        "knob {} ({}) scroll -> {}",
                        label, param.name(),
                        param.normalized_value_to_string(
                            knob_param_norm(param, g.raw, detents),
                            true)));
                }
            }
        }
        ctx.data_mut(|d| d.insert_temp(gid, g));
        // While dragging show the raw-derived (snapped) position;
        // the host echo of our own set can lag a frame. Otherwise
        // follow the parameter (automation/preset/auto moves).
        // Arc/pointer in knob space (detent range = full
        // sweep); readout from the parameter value itself.
        let norm = if g.dragging {
            knob_display_norm(param, g.raw, detents)
        } else {
            knob_space_from_param(
                param, param.modulated_normalized_value(), detents)
        };
        let readout_norm = if g.dragging {
            knob_param_norm(param, g.raw, detents)
        } else {
            param.modulated_normalized_value()
        };
        let center = rect.center();
        let radius = size * 0.5;
        let painter = ui.painter();
        // Outer glow ring + body with radial-ish shading (layered circles).
        painter.circle_filled(center, radius, egui::Color32::from_rgb(14, 15, 17));
        painter.circle_stroke(center, radius - 0.5,
            egui::Stroke::new(1.0, accent().gamma_multiply(0.55)));
        // Metallic body: dark gunmetal with a brushed highlight sweep.
        painter.circle_filled(center, radius * 0.78, egui::Color32::from_rgb(38, 40, 44));
        painter.circle_stroke(center, radius * 0.78,
            egui::Stroke::new(1.0, egui::Color32::from_rgb(105, 108, 114)));
        painter.circle_filled(
            center - egui::vec2(radius * 0.20, radius * 0.26),
            radius * 0.50, egui::Color32::from_rgb(90, 93, 99).gamma_multiply(0.55));
        painter.circle_filled(
            center + egui::vec2(radius * 0.24, radius * 0.30),
            radius * 0.42, egui::Color32::from_rgb(10, 11, 12).gamma_multiply(0.7));
        // Tick marks around the dial: at each detent for a
        // detent knob (so ticks, arc and pointer agree),
        // else eleven even ticks.
        let tick_fracs: Vec<f32> = match detents {
            Some(ds) => ds.iter().map(|d| detent_space(*d, ds)).collect(),
            None => (0..=10).map(|i| i as f32 / 10.0).collect(),
        };
        for f in tick_fracs {
            let a = std::f32::consts::FRAC_PI_4 * 3.0
                + std::f32::consts::FRAC_PI_2 * 3.0 * f;
            let dir = egui::vec2(a.cos(), a.sin());
            painter.line_segment(
                [center + dir * (radius + 2.0), center + dir * (radius + 5.0)],
                egui::Stroke::new(1.0, MUTED.gamma_multiply(0.65)));
        }
        // Value arc: -225°..45° sweep (270°), starting bottom-left.
        let start = std::f32::consts::FRAC_PI_4 * 3.0; // 135° in screen coords (y down)
        let sweep = std::f32::consts::FRAC_PI_2 * 3.0; // 270°
        let arc_r = radius - 3.0;
        let steps = 48;
        // Track arc.
        for i in 0..steps {
            let a0 = start + sweep * i as f32 / steps as f32;
            let a1 = start + sweep * (i + 1) as f32 / steps as f32;
            painter.line_segment(
                [center + egui::vec2(a0.cos(), a0.sin()) * arc_r,
                 center + egui::vec2(a1.cos(), a1.sin()) * arc_r],
                egui::Stroke::new(3.0, track()));
        }
        // Value arc, ending exactly at the pointer angle
        // (partial last segment, no step quantization).
        let arc_end = start + sweep * norm;
        for i in 0..steps {
            let a0 = start + sweep * i as f32 / steps as f32;
            if a0 >= arc_end { break; }
            let a1 = (start + sweep * (i + 1) as f32 / steps as f32)
                .min(arc_end);
            let color = accent(); // single-color arc
            painter.line_segment(
                [center + egui::vec2(a0.cos(), a0.sin()) * arc_r,
                 center + egui::vec2(a1.cos(), a1.sin()) * arc_r],
                egui::Stroke::new(3.0, color));
        }
        // Pointer.
        let ang = start + sweep * norm;
        let dir = egui::vec2(ang.cos(), ang.sin());
        painter.line_segment(
            [center + dir * radius * 0.30, center + dir * radius * 0.68],
            egui::Stroke::new(2.5, STAR));
        painter.circle_filled(center, 2.5, accent_light());
        ui.label(egui::RichText::new(label).color(MUTED).size(10.0));
        ui.label(egui::RichText::new(param.normalized_value_to_string(readout_norm, true))
            .color(STAR).size(10.5).monospace());
    });
}

/// Pill on/off toggle for a BoolParam.
fn toggle(ui: &mut egui::Ui, setter: &ParamSetter, param: &BoolParam, label: &str) {
    let on = param.value();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(64.0, 22.0), egui::Sense::click());
    if response.clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, !on);
        setter.end_set_parameter(param);
    }
    let painter = ui.painter();
    let bg = if on { accent() } else { track() };
    painter.rect_filled(rect, 11.0, bg);
    let knob_cx = if on { rect.right() - 11.0 } else { rect.left() + 11.0 };
    painter.circle_filled(egui::pos2(knob_cx, rect.center().y), 8.0, STAR);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(rect.left() + if on { 6.0 } else { 24.0 }, rect.top()),
        egui::pos2(rect.right() - if on { 24.0 } else { 6.0 }, rect.bottom()));
    painter.text(text_rect.center(), egui::Align2::CENTER_CENTER,
        if on { "ON" } else { "OFF" },
        egui::FontId::proportional(9.0), STAR);
    if !label.is_empty() {
        ui.label(egui::RichText::new(label).color(MUTED).size(10.5));
    }
}

/// Large physical-style toggle switch (Shawn, 2026-12-16: Interstellar Auto
/// controls "should really be like an on and off toggle switch"
/// and "more prominent"): recessed track, chunky sliding lever
/// with grip lines, ON/OFF labels, strong blue fill + glow ring
/// when on. Impossible to miss. Returns true when clicked.
fn big_switch(ui: &mut egui::Ui, label: &str, on: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, 34.0), egui::Sense::click());
    let painter = ui.painter();
    // Glow ring when on.
    if on {
        painter.rect_stroke(rect.expand(2.0), 17.0,
            egui::Stroke::new(2.0, accent().gamma_multiply(0.45)),
            egui::StrokeKind::Outside);
    }
    // Recessed track.
    painter.rect_filled(rect, 17.0,
        if on { accent() } else if rs() { egui::Color32::from_rgb(24, 30, 42) } else { egui::Color32::from_rgb(38, 42, 47) });
    painter.rect_stroke(rect, 17.0,
        egui::Stroke::new(1.5, if on { accent_light() } else { MUTED.gamma_multiply(0.8) }),
        egui::StrokeKind::Inside);
    // Sliding lever (chunky thumb with grip lines).
    let lever_w = 46.0;
    let lever = egui::Rect::from_min_size(
        egui::pos2(if on { rect.right() - lever_w - 3.0 }
                   else { rect.left() + 3.0 }, rect.top() + 3.0),
        egui::vec2(lever_w, rect.height() - 6.0));
    painter.rect_filled(lever, 14.0,
        if on { egui::Color32::from_rgb(235, 244, 255) }
        else { egui::Color32::from_rgb(90, 98, 110) });
    painter.rect_stroke(lever, 14.0,
        egui::Stroke::new(1.0, egui::Color32::from_rgb(10, 16, 26)),
        egui::StrokeKind::Inside);
    for dx in [-8.0f32, 0.0, 8.0] {
        let x = lever.center().x + dx;
        painter.line_segment(
            [egui::pos2(x, lever.top() + 7.0),
             egui::pos2(x, lever.bottom() - 7.0)],
            egui::Stroke::new(2.0, egui::Color32::from_rgb(60, 72, 90)));
    }
    // Label + state on the exposed track side, bold.
    let text_rect = if on {
        egui::Rect::from_min_max(rect.left_top(),
            egui::pos2(lever.left(), rect.bottom()))
    } else {
        egui::Rect::from_min_max(
            egui::pos2(lever.right(), rect.top()), rect.right_bottom())
    };
    // Label + state must FIT the exposed track (Shawn: "look at
    // the button, sheesh" — "Auto loudness OFF" overflowed its
    // ~101px side and overlapped the lever). Two lines when the
    // label is long: name on top, ON/OFF below, both centered in
    // the exposed rect with padding; short labels stay one line.
    let exposed_w = text_rect.width() - 10.0;
    let one_line = format!("{label} {}", if on { "ON" } else { "OFF" });
    let color = if on { egui::Color32::from_rgb(8, 16, 28) } else { STAR };
    if one_line.len() as f32 * 7.2 <= exposed_w {
        painter.text(text_rect.center(), egui::Align2::CENTER_CENTER,
            one_line, egui::FontId::proportional(13.0), color);
    } else {
        painter.text(egui::pos2(text_rect.center().x, text_rect.center().y - 8.0),
            egui::Align2::CENTER_CENTER, label,
            egui::FontId::proportional(10.5), color);
        painter.text(egui::pos2(text_rect.center().x, text_rect.center().y + 8.0),
            egui::Align2::CENTER_CENTER, if on { "ON" } else { "OFF" },
            egui::FontId::proportional(12.0), color);
    }
    response.clicked()
}

/// Interstellar Auto hero switch (Shawn: "definitely don't make
/// this look like a normal auto button"): starfield track, planet
/// lever with orbit ring, glow when engaged, segmented sci-fi
/// label. Still unmistakably a toggle: ON/OFF readable at a glance.
fn hero_switch(ui: &mut egui::Ui, on: bool, width: f32, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, 44.0), egui::Sense::click());
    let painter = ui.painter();
    if on {
        for (expand, alpha) in [(5.0, 0.18), (3.0, 0.30), (1.5, 0.45)] {
            painter.rect_stroke(rect.expand(expand), 22.0,
                egui::Stroke::new(2.0, accent().gamma_multiply(alpha)),
                egui::StrokeKind::Outside);
        }
    }
    painter.rect_filled(rect, 22.0,
        if on { egui::Color32::from_rgb(10, 32, 64) }
        else { egui::Color32::from_rgb(8, 12, 22) });
    painter.rect_stroke(rect, 22.0,
        egui::Stroke::new(1.5, if on { accent() } else { MUTED.gamma_multiply(0.8) }),
        egui::StrokeKind::Inside);
    // Deterministic starfield inside the track.
    for i in 0..28 {
        let fx = ((i * 67 + 13) % 97) as f32 / 97.0;
        let fy = ((i * 41 + 7) % 89) as f32 / 89.0;
        let pos = egui::pos2(rect.left() + 8.0 + fx * (rect.width() - 16.0),
                             rect.top() + 6.0 + fy * (rect.height() - 12.0));
        let bright = if on { 0.9 } else { 0.45 };
        painter.circle_filled(pos, if i % 5 == 0 { 1.6 } else { 1.0 },
            STAR.gamma_multiply(bright * (0.4 + 0.6 * fy)));
    }
    // Planet lever with orbit ring. The ring extends planet_r+7
    // horizontally; the text area starts clear of the ring so the
    // planet never overlaps the label (Shawn screenshot: lever
    // crowded the "I" and the label clipped at the right edge).
    let planet_r = 13.0;
    let cx = if on { rect.right() - planet_r - 9.0 }
             else { rect.left() + planet_r + 9.0 };
    let center = egui::pos2(cx, rect.center().y);
    let ring_pts: Vec<egui::Pos2> = (0..=40).map(|i| {
        let a = i as f32 / 40.0 * std::f32::consts::TAU;
        // Tilted ellipse orbit.
        let (x, y) = (a.cos() * (planet_r + 7.0), a.sin() * 6.0);
        center + egui::vec2(x, y + x * -0.18)
    }).collect();
    for w in ring_pts.windows(2) {
        painter.line_segment([w[0], w[1]],
            egui::Stroke::new(1.5, if on { steel() } else { MUTED }));
    }
    painter.circle_filled(center, planet_r,
        if on { accent() } else { egui::Color32::from_rgb(70, 78, 92) });
    painter.circle_filled(center - egui::vec2(5.0, 5.0), planet_r * 0.55,
        STAR.gamma_multiply(if on { 0.55 } else { 0.25 }));
    painter.circle_stroke(center, planet_r,
        egui::Stroke::new(1.5, STAR.gamma_multiply(0.8)));
    // Segmented sci-fi label + state, in the exposed track area
    // clear of the orbit ring, with padding at the track edge.
    let ring_extent = planet_r + 7.0;
    let text_rect = if on {
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + 10.0, rect.top()),
            egui::pos2(center.x - ring_extent - 8.0, rect.bottom()))
    } else {
        egui::Rect::from_min_max(
            egui::pos2(center.x + ring_extent + 8.0, rect.top()),
            egui::pos2(rect.right() - 10.0, rect.bottom()))
    };
    // Measured font-fit: shrink until the full label fits the
    // text area — never clip (Orbitron is wide; 212px switch
    // clipped the final "O" in Shawn's screenshot).
    let label_color = if on { STAR } else { MUTED };
    let mut font = title_font_id(ui.ctx());
    font.size = 13.0;
    while font.size > 8.0
        && painter.layout_no_wrap(label.to_owned(),
               font.clone(), label_color).size().x > text_rect.width() {
        font.size -= 0.5;
    }
    painter.text(egui::pos2(text_rect.center().x, text_rect.center().y - 8.0),
        egui::Align2::CENTER_CENTER, label, font,
        label_color);
    // ON/OFF state centered under the label, same text area.
    painter.text(egui::pos2(text_rect.center().x, text_rect.center().y + 9.0),
        egui::Align2::CENTER_CENTER, if on { "ON" } else { "OFF" },
        egui::FontId::proportional(11.0),
        if on { steel() } else { MUTED });
    response.clicked()
}

fn meter(ui: &mut egui::Ui, label: &str, value: f32, min: f32, max: f32,
         text: String, width: f32) {
    ui.horizontal(|ui| {
        ui.add_sized([74.0, 14.0],
            egui::Label::new(egui::RichText::new(label).color(MUTED).size(10.5)));
        let frac = ((value - min) / (max - min)).clamp(0.0, 1.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 12.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, track());
        let mut fill = rect;
        fill.set_width(rect.width() * frac);
        let color = if frac > 0.92 { PINK } else if frac > 0.75 { accent() } else { steel() };
        painter.rect_filled(fill, 4.0, color);
        // Scale ticks every quarter.
        for t in [0.25f32, 0.5, 0.75] {
            let x = rect.left() + rect.width() * t;
            painter.line_segment(
                [egui::pos2(x, rect.top() + 2.0), egui::pos2(x, rect.bottom() - 2.0)],
                egui::Stroke::new(1.0, SPACE_BG.gamma_multiply(0.8)));
        }
        ui.label(egui::RichText::new(text).color(STAR).size(10.5).monospace());
    });
}

/// Gain-reduction bar (fills from the right, pink).
fn gr_meter(ui: &mut egui::Ui, gr_db: f32, width: f32) {
    let frac = (-gr_db / 12.0).clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 8.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, track());
    let mut fill = rect;
    fill.set_left(rect.right() - rect.width() * frac);
    painter.rect_filled(fill, 3.0, PINK);
    for t in [0.25f32, 0.5, 0.75] {
        let x = rect.left() + rect.width() * t;
        painter.line_segment(
            [egui::pos2(x, rect.top() + 1.0), egui::pos2(x, rect.bottom() - 1.0)],
            egui::Stroke::new(1.0, SPACE_BG.gamma_multiply(0.8)));
    }
}

/// Parametric-EQ-style curve graph (Shawn, 2026-12-16: "show the
/// actual EQ curve like a parametric EQ view"): smooth continuous
/// curves on a log-frequency axis with dB gridlines/labels —
/// reference, your track, and your track after EQ (auto correction
/// x Amount + fader gains) with band nodes and fill between your
/// track and the after-EQ curve. Not connected dots.
fn curve_graph(ui: &mut egui::Ui, setter: &ParamSetter,
               params: &MasteringParams, input: &[f32; EQ_BANDS],
               reference: Option<&[f32; EQ_BANDS]>, auto: &[f32; EQ_BANDS],
               amount: f32, faders: &[f32; EQ_BANDS],
               modes: &[[f32; 64]; 5], mb_gr: &[f32; 4], height: f32) {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click_and_drag());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(20, 21, 24));
    painter.rect_stroke(rect, 8.0,
        egui::Stroke::new(1.0, accent().gamma_multiply(0.35)), egui::StrokeKind::Inside);
    // Plot area leaves room for dB labels (left) + freq labels (bottom).
    let plot = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 30.0, rect.top() + 8.0),
        egui::pos2(rect.right() - 8.0, rect.bottom() - 16.0));
    let (fmin, fmax) = (40.0f32, 16000.0f32);
    let x_of = |f: f32| {
        let t = (f.ln() - fmin.ln()) / (fmax.ln() - fmin.ln());
        plot.left() + t.clamp(0.0, 1.0) * plot.width()
    };
    let y_of = |db: f32| {
        let t = ((db + 18.0) / 24.0).clamp(0.0, 1.0);
        plot.bottom() - t * plot.height()
    };
    // Grid: log-frequency verticals, dB horizontals with labels.
    for f in [50.0f32, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0] {
        let x = x_of(f);
        painter.line_segment([egui::pos2(x, plot.top()),
                              egui::pos2(x, plot.bottom())],
            egui::Stroke::new(1.0, track().gamma_multiply(0.55)));
        painter.text(egui::pos2(x, rect.bottom() - 8.0), egui::Align2::CENTER_CENTER,
            if f >= 1000.0 { format!("{:.0}k", f / 1000.0) } else { format!("{f:.0}") },
            egui::FontId::proportional(8.5), MUTED);
    }
    for db in [-12.0f32, -6.0, 0.0, 6.0] {
        let y = y_of(db);
        painter.line_segment([egui::pos2(plot.left(), y),
                              egui::pos2(plot.right(), y)],
            egui::Stroke::new(if db == 0.0 { 1.5 } else { 1.0 },
                if db == 0.0 { MUTED.gamma_multiply(0.8) }
                else { track().gamma_multiply(0.55) }));
        painter.text(egui::pos2(rect.left() + 15.0, y), egui::Align2::CENTER_CENTER,
            format!("{db:+.0}"), egui::FontId::proportional(8.5), MUTED);
    }
    // Multiband compressor activity: crossover regions shaded by
    // current GR per band (intensity = how hard it's hitting),
    // crossover lines labeled — see which frequencies the
    // compressor is hitting in real time (Shawn, 2026-12-16).
    {
        let edges = [40.0f32, 120.0, 800.0, 4000.0, 16000.0];
        for band in 0..4 {
            let intensity = (-mb_gr[band] / 8.0).clamp(0.0, 1.0);
            if intensity > 0.02 {
                let r = egui::Rect::from_min_max(
                    egui::pos2(x_of(edges[band]), plot.top()),
                    egui::pos2(x_of(edges[band + 1]), plot.bottom()));
                painter.rect_filled(r, 0.0,
                    PINK.gamma_multiply(0.05 + 0.30 * intensity));
            }
        }
        for f in [120.0f32, 800.0, 4000.0] {
            let x = x_of(f);
            painter.line_segment([egui::pos2(x, plot.top()),
                                  egui::pos2(x, plot.bottom())],
                egui::Stroke::new(1.0, PINK.gamma_multiply(0.55)));
            painter.text(egui::pos2(x + 3.0, plot.top() + 8.0),
                egui::Align2::LEFT_CENTER,
                if f >= 1000.0 { format!("{:.0}k", f / 1000.0) }
                else { format!("{f:.0}") },
                egui::FontId::proportional(8.5), PINK);
        }
    }
    // Analyzer traces (TB modes): Off / L+R sum (default) /
    // L/R pan / S/M width. Faint, behind the response curve.
    {
        let mode = params.analyzer_mode.value().round() as i32;
        let traces: &[(usize, egui::Color32)] = match mode {
            0 => &[],
            2 => &[(1, steel()), (2, PINK)],
            3 => &[(3, steel()), (4, PINK)],
            _ => &[(0, accent_light())],
        };
        for (m, color) in traces {
            let bins = &modes[*m];
            let pts: Vec<egui::Pos2> = (0..64).map(|i| {
                let t = i as f32 / 63.0;
                let x = plot.left() + t * plot.width();
                let frac = ((bins[i] + 60.0) / 60.0).clamp(0.0, 1.0);
                egui::pos2(x, plot.bottom() - frac * plot.height())
            }).collect();
            for w in pts.windows(2) {
                let quad = vec![w[0], w[1],
                    egui::pos2(w[1].x, plot.bottom()),
                    egui::pos2(w[0].x, plot.bottom())];
                painter.add(egui::Shape::convex_polygon(
                    quad, color.gamma_multiply(0.10), egui::Stroke::NONE));
                painter.line_segment([w[0], w[1]],
                    egui::Stroke::new(1.2, color.gamma_multiply(0.55)));
            }
        }
    }
    // Smooth curve through the 8 band values: Catmull-Rom in
    // log-frequency space, sampled densely, flat beyond the ends.
    let smooth = |curve: &[f32; EQ_BANDS]| -> Vec<egui::Pos2> {
        let xs: Vec<f32> = EQ_FREQS.iter().map(|f| f.ln()).collect();
        let at = |lf: f32| -> f32 {
            if lf <= xs[0] { return curve[0]; }
            if lf >= xs[EQ_BANDS - 1] { return curve[EQ_BANDS - 1]; }
            let i = (0..EQ_BANDS - 1).find(|&i| lf <= xs[i + 1]).unwrap();
            let t = (lf - xs[i]) / (xs[i + 1] - xs[i]);
            let p0 = curve[i.saturating_sub(1)];
            let p1 = curve[i];
            let p2 = curve[i + 1];
            let p3 = curve[(i + 2).min(EQ_BANDS - 1)];
            let (t2, t3) = (t * t, t * t * t);
            0.5 * ((2.0 * p1) + (-p0 + p2) * t
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
        };
        (0..=140).map(|i| {
            let lf = fmin.ln() + (fmax.ln() - fmin.ln()) * i as f32 / 140.0;
            egui::pos2(x_of(lf.exp()), y_of(at(lf)))
        }).collect()
    };
    let stroke_curve = |pts: &[egui::Pos2], color: egui::Color32, w: f32| {
        for seg in pts.windows(2) {
            painter.line_segment([seg[0], seg[1]], egui::Stroke::new(w, color));
        }
    };
    // PRIMARY curve = actual parametric filter response (combined
    // biquad magnitude, like TB Parametric), 0 dB center, filled.
    // Reference/track shape curves are faint behind it.
    let gains: [f32; EQ_BANDS] = std::array::from_fn(
        |i| faders[i] + auto[i] * amount);
    // Build the 8 band biquads once per frame and evaluate the
    // curve from them (was: rebuilding all 8 — powf/sin/cos each
    // — plus re-reading 24 params for every one of ~169 curve
    // points). Same coefficients, same curve.
    let freqs = params.eq_freqs();
    let qs = params.eq_qs();
    let eq_bands = crate::dsp::eq_bands(
        48000.0, &freqs, &qs, &gains, &params.eq_types());
    let resp_at = |f: f32| crate::dsp::eq_response_of(&eq_bands, 48000.0, f);
    let after: [f32; EQ_BANDS] = std::array::from_fn(
        |i| resp_at(freqs[i]));
    let resp_pts: Vec<egui::Pos2> = (0..=160).map(|i| {
        let lf = fmin.ln() + (fmax.ln() - fmin.ln()) * i as f32 / 160.0;
        egui::pos2(x_of(lf.exp()), y_of(resp_at(lf.exp())))
    }).collect();
    let zero_y = y_of(0.0);
    for w in resp_pts.windows(2) {
        let quad = vec![w[0], w[1],
            egui::pos2(w[1].x, zero_y), egui::pos2(w[0].x, zero_y)];
        painter.add(egui::Shape::convex_polygon(
            quad, accent().gamma_multiply(0.22), egui::Stroke::NONE));
    }
    if let Some(r) = reference {
        stroke_curve(&smooth(r), steel().gamma_multiply(0.55), 1.5);
    }
    stroke_curve(&smooth(input), accent_light().gamma_multiply(0.55), 1.5);
    stroke_curve(&resp_pts, accent(), 3.0);
    // True parametric nodes (Shawn): drag = frequency/gain,
    // scroll over a node = Q, double-click resets the band.
    let gain_params = [&params.eq1, &params.eq2, &params.eq3, &params.eq4,
                       &params.eq5, &params.eq6, &params.eq7, &params.eq8];
    let freq_params = [&params.eqf1, &params.eqf2, &params.eqf3, &params.eqf4,
                       &params.eqf5, &params.eqf6, &params.eqf7, &params.eqf8];
    let q_params = [&params.eqq1, &params.eqq2, &params.eqq3, &params.eqq4,
                    &params.eqq5, &params.eqq6, &params.eqq7, &params.eqq8];
    let mut hovered: Option<usize> = None;
    if let Some(pos) = response.hover_pos() {
        let mut best = 28.0f32; // generous node hit target
        for i in 0..EQ_BANDS {
            let pt = egui::pos2(x_of(freqs[i]), y_of(after[i]));
            let d = pt.distance(pos);
            if d < best { best = d; hovered = Some(i); }
        }
    }
    // Drag capture: once grabbed, the node stays grabbed even if
    // the pointer outruns it (comfortable frequency sweeps).
    let drag_id = egui::Id::new("mr_eq_drag_node");
    if response.drag_started() {
        if let Some(i) = hovered {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, i));
        }
    }
    if response.drag_stopped() {
        ui.ctx().data_mut(|d| d.insert_temp(drag_id, usize::MAX));
    }
    let drag_node = ui.ctx().data(|d| d.get_temp::<usize>(drag_id))
        .filter(|i| *i < EQ_BANDS);
    if let Some(i) = drag_node.or(hovered) {
        if response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                // Horizontal -> frequency (log), vertical -> gain.
                // Shift = fine drag (quarter-speed relative moves).
                let fine = ui.input(|inp| inp.modifiers.shift);
                let (f, gain) = if fine {
                    let d = response.drag_delta();
                    let octaves = d.x / plot.width()
                        * ((fmax / fmin).log2()) * 0.25;
                    let f = (freqs[i] * 2f32.powf(octaves))
                        .clamp(fmin, fmax);
                    let db_per_px = 24.0 / plot.height();
                    let gain = (faders[i] - d.y * db_per_px * 0.25)
                        .clamp(-12.0, 12.0);
                    (f, gain)
                } else {
                    let t = ((pos.x - plot.left()) / plot.width())
                        .clamp(0.0, 1.0);
                    let f = (fmin.ln() + t * (fmax.ln() - fmin.ln())).exp();
                    let db = ((plot.bottom() - pos.y) / plot.height())
                        .clamp(0.0, 1.0) * 24.0 - 18.0;
                    (f, (db - auto[i] * amount).clamp(-12.0, 12.0))
                };
                setter.begin_set_parameter(freq_params[i]);
                setter.set_parameter(freq_params[i], f);
                setter.end_set_parameter(freq_params[i]);
                setter.begin_set_parameter(gain_params[i]);
                setter.set_parameter(gain_params[i], gain);
                setter.end_set_parameter(gain_params[i]);
            }
        }
        let scroll = ui.input(|inp| inp.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let q = (qs[i] * (1.0 + scroll * 0.002)).clamp(0.4, 8.0);
            setter.begin_set_parameter(q_params[i]);
            setter.set_parameter(q_params[i], q);
            setter.end_set_parameter(q_params[i]);
        }
        if response.double_clicked() {
            for p in [gain_params[i], freq_params[i], q_params[i]] {
                setter.begin_set_parameter(p);
                setter.set_parameter_normalized(p, p.default_normalized_value());
                setter.end_set_parameter(p);
            }
        }
    }
    let sel_id = egui::Id::new("mr_eq_selected");
    let mut selected = ui.ctx().data(|d| d.get_temp::<usize>(sel_id)).unwrap_or(3);
    if response.clicked() {
        if let Some(i) = hovered { selected = i; }
        else if let Some(pos) = response.interact_pointer_pos() {
            // Pro-Q style: click anywhere on the curve moves the
            // nearest band there (freq + gain), selects it.
            if plot.contains(pos) {
                let t = ((pos.x - plot.left()) / plot.width())
                    .clamp(0.0, 1.0);
                let f = (fmin.ln() + t * (fmax.ln() - fmin.ln())).exp();
                let i = (0..EQ_BANDS).min_by(|a, b| {
                    (freqs[*a].ln() - f.ln()).abs()
                        .partial_cmp(&(freqs[*b].ln() - f.ln()).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                }).unwrap_or(0);
                selected = i;
                setter.begin_set_parameter(freq_params[i]);
                setter.set_parameter(freq_params[i], f);
                setter.end_set_parameter(freq_params[i]);
                let db = ((plot.bottom() - pos.y) / plot.height())
                    .clamp(0.0, 1.0) * 24.0 - 18.0;
                let gain = (db - auto[i] * amount).clamp(-12.0, 12.0);
                setter.begin_set_parameter(gain_params[i]);
                setter.set_parameter(gain_params[i], gain);
                setter.end_set_parameter(gain_params[i]);
            }
        }
    }
    if response.dragged() {
        if let Some(i) = hovered { selected = i; }
    }
    ui.ctx().data_mut(|d| d.insert_temp(sel_id, selected));
    for i in 0..EQ_BANDS {
        let pt = egui::pos2(x_of(freqs[i]), y_of(after[i]));
        let r = if selected == i { 13.0 } else if hovered == Some(i) { 11.5 } else { 10.0 };
        painter.circle_filled(pt, r,
            if selected == i { STAR } else { accent() });
        painter.circle_stroke(pt, r, egui::Stroke::new(1.5,
            if selected == i { accent() } else { STAR }));
        painter.text(pt, egui::Align2::CENTER_CENTER,
            format!("{}", i + 1), egui::FontId::proportional(11.5),
            if selected == i { egui::Color32::from_rgb(8, 16, 28) } else { STAR });
        if hovered == Some(i) || drag_node == Some(i) {
            painter.text(egui::pos2(pt.x, pt.y - 20.0),
                egui::Align2::CENTER_CENTER,
                format!("{:.0} Hz {:+.1} dB Q {:.1}",
                    freqs[i], faders[i] + auto[i] * amount, qs[i]),
                egui::FontId::proportional(11.0), STAR);
        }
    }
    let legend = [("Response", accent()), ("Reference", steel()), ("Your track", accent_light())];
    for (i, (text, color)) in legend.iter().enumerate() {
        painter.text(egui::pos2(plot.left() + 8.0, plot.top() + 10.0 + 14.0 * i as f32),
            egui::Align2::LEFT_CENTER, format!("\u{2014} {text}"),
            egui::FontId::proportional(10.0), *color);
    }
}

/// LUFS history graph (short-term, -14 target line) — lives in
/// the loudness bridge near the LUFS settings (Shawn), not footer.
fn lufs_history(ui: &mut egui::Ui, ctx: &egui::Context,
                short_term: f32, width: f32) {
    let hist_id = egui::Id::new("mr_loud_history");
    let mut hist = ctx.data(|d| d.get_temp::<Vec<f32>>(hist_id))
        .unwrap_or_default();
    let tick_id = egui::Id::new("mr_loud_history_tick");
    let now = ctx.input(|i| i.time);
    let last = ctx.data(|d| d.get_temp::<f64>(tick_id)).unwrap_or(0.0);
    if now - last >= 0.25 && short_term > -69.0 {
        ctx.data_mut(|d| d.insert_temp(tick_id, now));
        hist.push(short_term);
        if hist.len() > 240 { hist.remove(0); }
        ctx.data_mut(|d| d.insert_temp(hist_id, hist.clone()));
    }
    ui.label(egui::RichText::new("LUFS HISTORY (SHORT-TERM)")
        .color(MUTED).size(9.5));
    let (hrect, _) = ui.allocate_exact_size(
        egui::vec2(width, 32.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(hrect, 3.0, track());
    let ty = hrect.bottom() - ((-14.0f32 + 30.0) / 24.0) * hrect.height();
    painter.line_segment(
        [egui::pos2(hrect.left(), ty), egui::pos2(hrect.right(), ty)],
        egui::Stroke::new(1.0, accent().gamma_multiply(0.8)));
    painter.text(egui::pos2(hrect.right() - 3.0, ty - 6.0),
        egui::Align2::RIGHT_CENTER, "-14",
        egui::FontId::proportional(9.0), accent());
    painter.text(egui::pos2(hrect.left() + 3.0, hrect.top() + 6.0),
        egui::Align2::LEFT_CENTER, "-6",
        egui::FontId::proportional(9.0), MUTED);
    painter.text(egui::pos2(hrect.left() + 3.0, hrect.bottom() - 6.0),
        egui::Align2::LEFT_CENTER, "-30",
        egui::FontId::proportional(9.0), MUTED);
    if hist.len() > 1 {
        let pts: Vec<egui::Pos2> = hist.iter().enumerate()
            .map(|(i, v)| egui::pos2(
                hrect.left() + hrect.width() * i as f32 / 239.0,
                hrect.bottom() - (((*v + 30.0) / 24.0)
                    .clamp(0.0, 1.0)) * hrect.height()))
            .collect();
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]],
                egui::Stroke::new(1.5, steel()));
        }
    }
}

/// Compressor activity strip: one mini GR bar per compressor with
/// numeric readout and peak-hold tick, so it's obvious at a glance
/// which compressor is hitting and by how much.
fn gr_strip(ui: &mut egui::Ui, items: &[(&str, f32)], peaks: &mut [f32; 6]) {
    ui.horizontal_top(|ui| {
        for (i, (label, gr)) in items.iter().enumerate() {
            // Peak hold with slow decay.
            peaks[i] = peaks[i].max(*gr);
            peaks[i] += 0.02; // decay toward 0 (gr is negative dB)
            if peaks[i] > 0.0 { peaks[i] = 0.0; }
            cell(ui, 40.0, 72.0, |ui| {
                let frac = (-gr / 12.0).clamp(0.0, 1.0);
                let peak_frac = (-peaks[i] / 12.0).clamp(0.0, 1.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(16.0, 34.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 3.0, track());
                let mut fill = rect;
                fill.set_top(rect.bottom() - rect.height() * frac);
                let color = if frac > 0.5 { PINK } else if frac > 0.2 { accent() } else { steel() };
                painter.rect_filled(fill, 3.0, color);
                let py = rect.bottom() - rect.height() * peak_frac;
                painter.line_segment(
                    [egui::pos2(rect.left() - 2.0, py), egui::pos2(rect.right() + 2.0, py)],
                    egui::Stroke::new(2.0, STAR));
                ui.label(egui::RichText::new(*label).color(MUTED).size(9.0));
                ui.label(egui::RichText::new(format!("{gr:.1}"))
                    .color(if *gr < -0.5 { PINK } else { STAR })
                    .size(10.0).monospace());
            });
        }
    });
}

/// Live front-end response curve (low cut + low-pass), moves with knobs.
fn frontend_curve(ui: &mut egui::Ui, hpf_on: bool, hpf_freq: f32,
                  lp_on: bool, lp_freq: f32, lp_res: f32,
                  spectrum: &[f32; 64]) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 74.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(20, 21, 24));
    painter.rect_stroke(rect, 8.0,
        egui::Stroke::new(1.0, accent().gamma_multiply(0.35)), egui::StrokeKind::Inside);
    let resp_db = |f: f32| -> f32 {
        let mut db = 0.0f32;
        if hpf_on {
            let r = f / hpf_freq.max(5.0);
            db += 10.0 * (r.powi(4) / (1.0 + r.powi(4))).log10();
        }
        if lp_on {
            let r = f / lp_freq.max(100.0);
            // 4th-order-ish rolloff with a resonance bump near cutoff.
            db += -10.0 * (1.0 + r.powi(8)).log10();
            let bump = (lp_res - 0.707).max(0.0) * 2.2
                * (-((f.ln() - lp_freq.ln()).powi(2)) / 0.08).exp();
            db += bump;
        }
        db
    };
    // Live spectrum trace behind the response curve.
    {
        let mut spts = Vec::with_capacity(64);
        for i in 0..64 {
            let t = i as f32 / 63.0;
            let x = rect.left() + 6.0 + t * (rect.width() - 12.0);
            let frac = ((spectrum[i] + 60.0) / 60.0).clamp(0.0, 1.0);
            let y = rect.bottom() - 4.0 - frac * (rect.height() - 12.0);
            spts.push(egui::pos2(x, y));
        }
        for w in spts.windows(2) {
            let quad = vec![w[0], w[1],
                egui::pos2(w[1].x, rect.bottom() - 4.0),
                egui::pos2(w[0].x, rect.bottom() - 4.0)];
            painter.add(egui::Shape::convex_polygon(
                quad, accent_light().gamma_multiply(0.14), egui::Stroke::NONE));
            painter.line_segment([w[0], w[1]],
                egui::Stroke::new(1.5, accent_light().gamma_multiply(0.75)));
        }
    }
    let mut pts = Vec::new();
    for i in 0..=72 {
        let t = i as f32 / 72.0;
        let f = (20f32.ln() + t * (20000f32.ln() - 20f32.ln())).exp();
        let db = resp_db(f).clamp(-36.0, 8.0);
        let x = rect.left() + 6.0 + t * (rect.width() - 12.0);
        let y = rect.top() + 8.0 + (8.0 - db) / 44.0 * (rect.height() - 16.0);
        pts.push(egui::pos2(x, y));
    }
    for w in pts.windows(2) {
        let quad = vec![w[0], w[1],
            egui::pos2(w[1].x, rect.bottom() - 4.0),
            egui::pos2(w[0].x, rect.bottom() - 4.0)];
        painter.add(egui::Shape::convex_polygon(
            quad, accent().gamma_multiply(0.16), egui::Stroke::NONE));
        painter.line_segment([w[0], w[1]], egui::Stroke::new(2.0, accent_light()));
    }
    painter.text(egui::pos2(rect.left() + 10.0, rect.bottom() - 10.0),
        egui::Align2::LEFT_CENTER, "20 Hz",
        egui::FontId::proportional(8.5), MUTED);
    painter.text(egui::pos2(rect.right() - 10.0, rect.bottom() - 10.0),
        egui::Align2::RIGHT_CENTER, "20 kHz",
        egui::FontId::proportional(8.5), MUTED);
}

const MANUAL: &[(&str, &str)] = &[
    ("The workflow", "1. Load a reference track (Load reference…).\n2. Play your song through once — the plugin analyzes its tonal curve and loudness live.\n3. Flip the Interstellar Auto switch in Reference Match ON (full chain: EQ + multiband + glue; the 'Auto match EQ only' button learns just the EQ): it learns during playthrough — matching EQ to the reference and dialing multiband + glue — then locks the settings and switches itself off — and Auto Loudness then starts learning automatically (sequenced after EQ/compressors settle, so it isn't chasing a moving target) and locks the output gain to target. Progress bars by the Interstellar Auto switch, Auto Loudness switch, and section Auto suggest buttons fill as learning settles and turn green DONE / LOCKED at 100%. Re-engage to re-learn. Set Amount and drag the EQ nodes any time — they never fight Interstellar Auto. Touching a multiband/glue knob switches Interstellar Auto off and hands you manual control; settings stay where they are.\n4. Interstellar Auto compression is gentle (~1-3 dB GR) with per-band makeup gain so perceived volume is preserved. Watch the GR bars — a little movement is glue, constant deep GR is squashing.\n5. Add Soft Clip Drive for perceived loudness if needed.\n6. Flip Auto loudness ON in the bridge: it learns during playthrough, then locks a fixed output gain for your LUFS target (-14 default for Spotify / DistroKid, ceiling -1.0 dBTP) and switches itself off. Render uses the locked gain; re-engage to re-learn after changes. Preset loads keep the locked gain and never switch Interstellar Auto/auto-loudness off.\n7. A/B against the reference (level-matched) to check your work.\nDesigned so you have to try real hard to make a master sound bad: auto corrections are capped gentle, the limiter ceiling is always enforced after output gain (gain can never push past it), soft clip never hard-clips, and The INPUT LEVEL traffic light in the bridge is the live input indicator: red TOO HOT (peaks above -1 dB or RMS above -12 — use Trim to -6 dB when it shows), amber TOO QUIET, green JUST RIGHT, grey NO SIGNAL. Mono check + correlation meter in the bridge warn when mono would cancel. Undo (header) steps back through auto/preset changes. LUFS history graph in the loudness bridge. EQ is a true parametric: numbered draggable nodes (freq/gain), scroll for Q, selected-node readout with filter type. Auto suggest/Auto match buttons learn in place: press, watch the progress bar and live adjustment, they settle and lock (Undo in the header steps back).\n8. Rendering/bounce: locked settings and locked loudness gain apply fixed; anything still learning freezes at its current values for the render (learning only advances in realtime playback), and the room corrector auto-bypasses so it never prints."),
    ("Loudness bridge", "Integrated is the whole-song loudness Spotify measures; Short-term and Momentary are live. True peak must stay at or below the ceiling (-1.0 dBTP default). The GR strip shows every compressor: multiband Low / Low-mid / High-mid / High, Glue, and Limiter — bar, number, and peak-hold tick."),
    ("Reference Match", "Parametric-EQ view: steel curve is the reference, light blue is your track, bright blue with band nodes is your track after EQ (Interstellar Auto correction x Amount + node gains); the filled area is the correction. Drag the numbered nodes to fine-tune on top of the auto dial. Amount scales how much of the correction applies."),
    ("Front End", "Low cut removes sub rumble (30 Hz default). Low-pass is your GLow replacement — Gain / Cut Off / Resonance, wide open by default. The curve shows the combined response live."),
    ("Multiband + Glue + Soft Clip", "Multiband compresses four bands separately; Glue is the bus compressor for cohesion; Soft Clip shaves transients smoothly for loudness without hard clipping. The Interstellar Auto switch (Reference Match) learns all of it; the individual Auto suggest buttons learn just their section. Everything auto learns during playthrough and locks when settled — no one-shot guesses, no continuous riding. Touching multiband/glue knobs during Interstellar Auto learning switches it off for manual control."),
    ("Room Corrector", "Off by default. Power button plus Frequency / Gain / Q knobs below it (defaults 120 Hz / -15 dB / Q 10, your TB EQ notch). Corrects your room while you mix and master — monitor only. It auto-bypasses during offline render, so it never prints into your bounce. Presets include these settings."),
    ("Standalone app", "Screenshot captures a set to Downloads: mastering-reality.png (main), mastering-reality-advisor.png, mastering-reality-manual.png, overwritten each run. Updates are automatic by default, no button press: the standalone checks on every opening and about every 6 hours while it stays open, including same-version patches, then downloads, verifies, installs silently (one permission prompt on Windows), and reopens itself with your knob settings restored. If Launching Reality is keeping a fresh update catalog that already covers this app, the background check defers to it and skips its own GitHub request; Check for updates and Reinstall / patch always check GitHub directly. If audio is playing when an update is found, it is staged instead and installs at the next idle moment — audio quiet for a minute, nothing fullscreen — or on the next opening; it never cuts a session off mid-playback. During a fullscreen game the download and verification still happen silently in the background with no focus steal or prompt; only the restart waits for a safe moment. A verified rollback copy of the current build is kept before installing (same-version patches included): if a new build crashes on its first launch, the next launch rolls back automatically and logs it, that exact build is not auto-installed again for a day (a patched build still is, and Reinstall / patch forces it), and a failed download or verification simply leaves the current version running. Declining the permission prompt pauses automatic install of that build for a day; Update now bypasses the pause. The App section always shows a status line with the version, last check time, and result, and after an update a dismissible note offers the changelog. The manual buttons stay: Check for updates checks now, Update now installs a staged update immediately, Dismiss hides the offer (the automatic install still happens when quiet or on next opening), Manual opens the release page, and Reinstall / patch forces the latest build (never downgrades). Updates live in the standalone only — the VST3 never updates itself, but updating through the standalone also updates the VST3. If your DAW has the plugin loaded during an update, the standalone updates first and the VST3 file is never swapped under the DAW: it is staged and swapped in automatically once the DAW closes, no button press. To update at all, open the standalone app. On Mac this is a beta build: same features, VST3 hosts only — Logic needs AU and is not supported."),
    ("Presets vs reference", "Preset = starting point; reference = target. Loading a reference changes nothing by itself. Flipping Interstellar Auto on overrides the preset's EQ with the reference match (Amount blends how much) and nudges compressor settings from wherever the preset put them. Loading a preset keeps Interstellar Auto/auto-loudness state and the locked loudness gain. Remove reference clears the reference curve/A-B; settings stay."),
    ("Advisor (optional) — how to use", "Off by default and fully optional: no polling, no startup cost, nothing happens until you press Advisor in the header and then Ask advisor. It needs Ollama running locally (127.0.0.1:11434 — same setup as File Namer AI); if it isn't reachable, the panel just says so and everything else works. Type a question (or leave it blank for a general read), pick from your installed models in the Model picker (remembered between sessions; a saved model that isn't installed is switched to one that is), and press Ask advisor. It reads the measurements — curve difference vs reference, compressor gain reduction, LUFS/true peak, current settings, preset — and suggests concrete tweaks in plain language. Limits: it cannot hear your audio, only the numbers; it proposes a settings list under its answer — nothing changes until you press Apply advisor suggestions (guardrail-clamped, Undo snapshot taken first); answers take as long as your local model takes. Typing: click the question box first. Spaces are rescued even when the DAW grabs the spacebar for transport; if other keystrokes still go missing, enable the DAW's send-all-keyboard-input-to-plugin option for this plugin (REAPER: right-click the plugin in the FX chain; FL Studio: wrapper keyboard-focus option). Same applies to the preset-name and node value fields."),
    ("Dynamic EQ / codec / album", "Dynamic EQ: select a section, set Dyn thr + range (range 0 = off; negative range tames the band when it exceeds threshold). Codec preview (App): rough streaming-encode approximation, monitor only, never prints. Album: save each track's loudness snapshot, Album check reports spread across tracks. Master report exports LUFS/true peak/settings to Downloads."),
    ("Loudness targets", "Target LUFS knob snaps to platform values (verified 2026): -19 Spotify Quiet, -16 Apple Music, -15 Deezer, -14 Spotify / YouTube / Amazon / Tidal (default), -11 Spotify Loud, -9 CD/club. Turning the knob briefly shows the platform name. Ceiling -1.0 dBTP. Soft clip to target (off by default, next to Auto loudness): while Auto Loudness is learning, if the limiter ceiling is what keeps loudness below target, it raises soft-clip drive in small steps (max 6 dB) instead of only output gain — same idea as Leveling Reality. It never hard-clips and does nothing while Auto Loudness is off."),
    ("Presets", "Header selector: < > steps through presets, the dropdown groups them by genre (Metal, Deathcore, Rock, Pop, Hip-Hop, EDM, Country, Jazz, Classical, Acoustic, R&B, Punk, Indie, Cinematic, Podcast, plus Default/Flat and Spotify Ready). Every factory preset targets -14 LUFS / -1.0 dBTP ceiling (genre character is in EQ/compression/drive; Target knob stays adjustable after loading). Restore preset resets everything to the selected preset's saved values (undoing Interstellar Auto/manual changes). Save preset… stores every parameter (room corrector included) as a file in Mastering Reality/Presets (Documents on Windows, ~/Library/Application Support on Mac); Delete removes a user preset. Works in the VST3 and standalone."),
    ("Diagnostics log", "On by default. The toggle, Copy log, Export log to Downloads, and Send log buttons are at the top of this Manual panel, in both the standalone and the VST3. The log is Mastering Reality/mastering-reality.log (Documents on Windows, ~/Library/Application Support on Mac), next to your user presets; it rotates at about 1 MB (one backup kept). It records startup and host sample rate/block size, preset and reference loads, auto learn/lock events, Advisor requests (model and success/failure only), update checks, and errors. No audio is recorded. If something misbehaves, press Send log: it opens a prefilled GitHub issue in your browser with the recent log (paths and usernames redacted, truncated to fit) for you to review, edit, and submit — nothing is sent until you submit it. Export log to Downloads saves a timestamped, sanitized copy (MasteringReality-diagnostics-<date>-<time>.log) in your Downloads folder to upload; one is also written there automatically if an update fails or a file looks quarantined, and crash reports land there too. Or press Copy log and paste it wherever you are reporting the problem: it copies the newest part of the log (about 24,000 characters, whole lines, paths and usernames redacted) with a header saying how many lines it kept, so a paste that truncates still ends with the newest lines."),
    ("Knobs", "Drag vertically. Shift = fine adjustment. Scroll wheel steps (Target steps between platform values). Double-click resets."),
];

/// Button-hit logging: label only, control characters
/// stripped and truncated; diag sanitizes paths/hosts and
/// throttles identical repeats. Pure label prep for tests.
fn button_log_label(text: &str) -> String {
    let cleaned: String = text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() > 40 {
        format!("{}...", trimmed.chars().take(40).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

fn log_button_hit(text: &str, response: &egui::Response)
    -> egui::Response {
    if response.clicked() {
        diag::log_line(format!(
            "button hit: {}", button_log_label(text)));
    }
    response.clone()
}

/// Which screen the overlays put the user on, plus whether
/// both are open at once (a mismatch: one overlay at a time
/// is the rule, so both-open means a routing bug). Pure.
fn overlay_screen(advisor_open: bool, manual_open: bool)
    -> (&'static str, bool) {
    match (advisor_open, manual_open) {
        (true, true) => ("advisor+manual", true),
        (true, false) => ("advisor", false),
        (false, true) => ("manual", false),
        (false, false) => ("main", false),
    }
}

fn action_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let response = ui.add(egui::Button::new(
        egui::RichText::new(text).color(STAR).size(11.5))
        .fill(if rs() { egui::Color32::from_rgb(34, 42, 56) } else { egui::Color32::from_rgb(42, 46, 51) })
        .stroke(egui::Stroke::new(1.0, accent().gamma_multiply(0.6)))
        .rounding(8.0));
    log_button_hit(text, &response)
}

/// Action button with an OBVIOUS engaged state: blue fill + dark
/// text + dot when active, plain dark when idle (Shawn, 2026-12-16:
/// "make it more obvious when the auto loudness and reset meters
/// are engaged").
fn engaged_button(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    if active {
        let response = ui.add(egui::Button::new(
            egui::RichText::new(text.to_string())
                .color(egui::Color32::from_rgb(8, 16, 28)).strong().size(11.5))
            .fill(accent())
            .stroke(egui::Stroke::new(1.5, accent_light()))
            .rounding(8.0));
        log_button_hit(text, &response)
    } else {
        action_button(ui, text)
    }
}

/// Updater button with a real disabled state: while locked it
/// renders greyed through egui (add_enabled), not merely
/// click-guarded, so a press visibly cannot retrigger.
fn updater_button(ui: &mut egui::Ui, text: &str, active: bool,
                  locked: bool) -> egui::Response {
    let button = if active {
        egui::Button::new(
            egui::RichText::new(text.to_string())
                .color(egui::Color32::from_rgb(8, 16, 28)).strong().size(11.5))
            .fill(accent())
            .stroke(egui::Stroke::new(1.5, accent_light()))
            .rounding(8.0)
    } else {
        egui::Button::new(
            egui::RichText::new(text).color(STAR).size(11.5))
            .fill(if rs() { egui::Color32::from_rgb(34, 42, 56) }
                  else { egui::Color32::from_rgb(42, 46, 51) })
            .stroke(egui::Stroke::new(1.0, accent().gamma_multiply(0.6)))
            .rounding(8.0)
    };
    let response = ui.add_enabled(!locked, button);
    log_button_hit(text, &response)
}

/// Which updater buttons lock, pure for tests: actively
/// checking/downloading/installing locks everything; staged/
/// deferred (not terminal) locks Check/Reinstall while Update
/// now stays available to force it.
fn updater_locks(busy: bool, staged: bool) -> (bool, bool) {
    // (check/reinstall locked, update-now row locked)
    (busy || staged, busy)
}

/// Momentary engaged flash (Reset meters etc.
/// confirmation): mark on click, stays lit briefly.
fn mark_flash(ctx: &egui::Context, key: &str) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(key), now));
}
fn flash_active(ctx: &egui::Context, key: &str, secs: f64) -> bool {
    let now = ctx.input(|i| i.time);
    ctx.data(|d| d.get_temp::<f64>(egui::Id::new(key)))
        .map(|t| now - t < secs).unwrap_or(false)
}

fn float_params(params: &MasteringParams) -> Vec<(&'static str, &FloatParam)> {
    vec![
        ("hpf_freq", &params.hpf_freq), ("lowpass_freq", &params.lowpass_freq),
        ("lowpass_res", &params.lowpass_res), ("lowpass_gain", &params.lowpass_gain),
        ("input_trim", &params.input_trim), ("eq_amount", &params.eq_amount),
        ("eq1", &params.eq1), ("eq2", &params.eq2), ("eq3", &params.eq3), ("eq4", &params.eq4),
        ("eq5", &params.eq5), ("eq6", &params.eq6), ("eq7", &params.eq7), ("eq8", &params.eq8),
        ("mb1_thr", &params.mb1_thr), ("mb1_ratio", &params.mb1_ratio),
        ("mb2_thr", &params.mb2_thr), ("mb2_ratio", &params.mb2_ratio),
        ("mb3_thr", &params.mb3_thr), ("mb3_ratio", &params.mb3_ratio),
        ("mb4_thr", &params.mb4_thr), ("mb4_ratio", &params.mb4_ratio),
        ("mb1_makeup", &params.mb1_makeup), ("mb2_makeup", &params.mb2_makeup),
        ("mb3_makeup", &params.mb3_makeup), ("mb4_makeup", &params.mb4_makeup),
        ("bus_makeup", &params.bus_makeup),
        ("bus_thr", &params.bus_thr), ("bus_ratio", &params.bus_ratio),
        ("bus_attack", &params.bus_attack), ("bus_release", &params.bus_release),
        ("clip_drive", &params.clip_drive), ("ceiling", &params.ceiling),
        ("target_lufs", &params.target_lufs), ("output_gain", &params.output_gain),
        ("room_freq", &params.room_freq), ("room_gain", &params.room_gain),
        ("room_q", &params.room_q),
        ("dyn1_thr", &params.dyn1_thr), ("dyn1_rng", &params.dyn1_rng),
        ("dyn2_thr", &params.dyn2_thr), ("dyn2_rng", &params.dyn2_rng),
        ("dyn3_thr", &params.dyn3_thr), ("dyn3_rng", &params.dyn3_rng),
        ("dyn4_thr", &params.dyn4_thr), ("dyn4_rng", &params.dyn4_rng),
        ("dyn5_thr", &params.dyn5_thr), ("dyn5_rng", &params.dyn5_rng),
        ("dyn6_thr", &params.dyn6_thr), ("dyn6_rng", &params.dyn6_rng),
        ("dyn7_thr", &params.dyn7_thr), ("dyn7_rng", &params.dyn7_rng),
        ("dyn8_thr", &params.dyn8_thr), ("dyn8_rng", &params.dyn8_rng),
    ]
}

fn bool_params(params: &MasteringParams) -> Vec<(&'static str, &BoolParam)> {
    vec![
        ("hpf_on", &params.hpf_on), ("lowpass_on", &params.lowpass_on),
        ("mb_on", &params.mb_on), ("bus_on", &params.bus_on),
        ("room_on", &params.room_on), ("ab_ref", &params.ab_ref),
        ("auto_on", &params.auto_on),
        ("auto_loudness_on", &params.auto_loudness_on),
        ("soft_clip_target", &params.soft_clip_target),
        ("codec_on", &params.codec_on),
    ]
}


fn eq_gain_params(params: &MasteringParams) -> [&FloatParam; EQ_BANDS] {
    [&params.eq1, &params.eq2, &params.eq3, &params.eq4,
     &params.eq5, &params.eq6, &params.eq7, &params.eq8]
}

/// EQ learning override (Shawn): learned correction drives the
/// node gain params directly — nodes visibly move from wherever
/// he set them toward learned values live, overriding manual
/// settings (Undo snapshot preserves them). auto_eq decays to 0
/// so total = node gain (no double-count). Non-finite suggestions
/// are ignored (panic/NaN guard — Auto match must never crash
/// the host). Returns max move for stability tracking.
fn apply_eq_override(setter: &ParamSetter, params: &MasteringParams,
                     shared: &Arc<Mutex<Shared>>,
                     suggestion: &[f32; EQ_BANDS], lerp: f32) -> f32 {
    let amount = params.eq_amount.value().clamp(0.0, 1.0);
    let mut max_move = 0.0f32;
    for (i, p) in eq_gain_params(params).iter().enumerate() {
        let target = suggestion[i] * amount;
        if !target.is_finite() { continue; }
        let cur = p.value();
        let d = target - cur;
        max_move = max_move.max(d.abs());
        if d.abs() > 0.01 {
            setter.begin_set_parameter(*p);
            setter.set_parameter(*p, cur + d * lerp.clamp(0.0, 1.0));
            setter.end_set_parameter(*p);
        }
    }
    if let Ok(mut s) = shared.lock() {
        for v in &mut s.auto_eq { *v *= 1.0 - lerp.clamp(0.0, 1.0); }
    }
    max_move
}

/// Snapshot/restore compressor params for Undo.
fn comp_snapshot(params: &MasteringParams) -> Vec<f32> {
    vec![params.mb1_thr.value(), params.mb1_ratio.value(),
         params.mb2_thr.value(), params.mb2_ratio.value(),
         params.mb3_thr.value(), params.mb3_ratio.value(),
         params.mb4_thr.value(), params.mb4_ratio.value(),
         params.bus_thr.value(), params.bus_ratio.value(),
         params.mb1_makeup.value(), params.mb2_makeup.value(),
         params.mb3_makeup.value(), params.mb4_makeup.value(),
         params.bus_makeup.value()]
}
fn comp_restore(setter: &ParamSetter, params: &MasteringParams, snap: &[f32]) {
    let ps = [&params.mb1_thr, &params.mb1_ratio, &params.mb2_thr,
              &params.mb2_ratio, &params.mb3_thr, &params.mb3_ratio,
              &params.mb4_thr, &params.mb4_ratio, &params.bus_thr,
              &params.bus_ratio, &params.mb1_makeup, &params.mb2_makeup,
              &params.mb3_makeup, &params.mb4_makeup, &params.bus_makeup];
    for (p, v) in ps.iter().zip(snap) {
        setter.begin_set_parameter(*p);
        setter.set_parameter(*p, *v);
        setter.end_set_parameter(*p);
    }
}

fn apply_preset(setter: &ParamSetter, params: &MasteringParams, preset: &crate::presets::Preset) {
    diag::log_line(format!("preset loaded: '{}' ({}{})", preset.name,
        preset.genre, if preset.factory { ", factory" } else { ", user" }));
    // Interstellar Auto and Auto loudness are session switches, not preset
    // content (Shawn: "auto loudness should just remain on if I
    // want to hit those LUFS targets"): loading a preset must NOT
    // switch them off. Interstellar Auto stays on and re-dials from the preset;
    // auto loudness stays engaged holding target, so its output
    // gain is preserved too. Only manual knob touches disengage.
    let keep_auto = params.auto_on.value();
    let keep_loud = params.auto_loudness_on.value();
    let keep_gain = params.output_gain.value();
    // Reset to defaults first so unspecified values don't leak across.
    for (_, param) in float_params(params) {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    for (id, param) in bool_params(params) {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, !matches!(id, "ab_ref" | "auto_on" | "auto_loudness_on" | "room_on" | "soft_clip_target" | "codec_on")); // defaults: all on except A/B, auto switches, room, soft-clip-to-target, codec
        setter.end_set_parameter(param);
    }
    for (id, param) in float_params(params) {
        if let Some(v) = preset.values.get(id) {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, *v);
            setter.end_set_parameter(param);
        }
    }
    for (id, param) in bool_params(params) {
        // Switch state in a saved preset never overrides the
        // switches as Shawn currently has them.
        if matches!(id, "auto_on" | "auto_loudness_on") { continue; }
        if let Some(v) = preset.bools.get(id) {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, *v);
            setter.end_set_parameter(param);
        }
    }
    // Restore session switches (and loudness-owned gain).
    setter.begin_set_parameter(&params.auto_on);
    setter.set_parameter(&params.auto_on, keep_auto);
    setter.end_set_parameter(&params.auto_on);
    setter.begin_set_parameter(&params.auto_loudness_on);
    setter.set_parameter(&params.auto_loudness_on, keep_loud);
    setter.end_set_parameter(&params.auto_loudness_on);
    if keep_loud {
        setter.begin_set_parameter(&params.output_gain);
        setter.set_parameter(&params.output_gain, keep_gain);
        setter.end_set_parameter(&params.output_gain);
    }
}

fn capture_preset(params: &MasteringParams, name: &str) -> crate::presets::Preset {
    crate::presets::Preset {
        name: name.to_string(),
        genre: "User".to_string(),
        factory: false,
        values: float_params(params).iter()
            .map(|(id, p)| (id.to_string(), p.value())).collect(),
        bools: bool_params(params).iter()
            .map(|(id, p)| (id.to_string(), p.value())).collect(),
    }
}

/// Snapshot every parameter before an update install exit, so
/// the reopened app restores unsaved knob settings exactly.
/// Standalone only (the VST3 never reaches an install path).
fn write_update_snapshot(params: &MasteringParams) {
    let snap = capture_preset(params, "Before update");
    let json = serde_json::json!({
        "name": snap.name, "values": snap.values, "bools": snap.bools,
    });
    let path = updater::state_snapshot_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match std::fs::write(&path, json.to_string()) {
        Ok(()) => diag::log_line(
            "update: parameter snapshot saved for restore".into()),
        Err(e) => diag::error(format!(
            "update: parameter snapshot failed: {e}")),
    }
}

/// Read and consume the pre-update snapshot, if one is waiting.
/// Consumed even when unparsable so a bad file cannot loop.
fn take_update_snapshot() -> Option<crate::presets::Preset> {
    let path = updater::state_snapshot_path();
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut values = std::collections::BTreeMap::new();
    if let Some(obj) = v.get("values").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let Some(f) = val.as_f64() {
                values.insert(k.clone(), f as f32);
            }
        }
    }
    let mut bools = std::collections::BTreeMap::new();
    if let Some(obj) = v.get("bools").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let Some(b) = val.as_bool() {
                bools.insert(k.clone(), b);
            }
        }
    }
    if values.is_empty() && bools.is_empty() {
        return None;
    }
    Some(crate::presets::Preset {
        name: "Before update".to_string(),
        genre: "User".to_string(),
        factory: false,
        values,
        bools,
    })
}

fn audio_is_active(shared: &Arc<Mutex<Shared>>) -> bool {
    shared.lock().map(|s| updater::audio_active(
        s.live_input_peak_db, s.momentary)).unwrap_or(false)
}

fn set_update_state(shared: &Arc<Mutex<Shared>>, busy: bool,
                    available: Option<updater::ReleaseInfo>,
                    status: String) {
    diag::set_update_status(&status);
    let was_busy = shared.lock().map(|s| s.update_busy)
        .unwrap_or(false);
    if let Ok(mut s) = shared.lock() {
        s.update_busy = busy;
        s.update_staged = false;
        s.update_available = available;
        s.update_status = status.clone();
    }
    if busy && !was_busy {
        diag::log_line("updater buttons locked".into());
    } else if !busy && was_busy {
        // Terminal state: the status line is the unlock reason
        // the user sees; log it as such.
        diag::log_line(format!(
            "updater buttons unlocked: {status}"));
    }
}

/// Atomically claim the updater lock for a press or an
/// automatic check. False means another updater action is
/// already in flight (double-click / overlapping check), so
/// the caller must not spawn anything.
fn try_lock_updater(shared: &Arc<Mutex<Shared>>, status: &str)
    -> bool {
    let claimed = shared.lock().map(|mut s| {
        if s.update_busy || s.update_staged {
            false
        } else {
            s.update_busy = true;
            s.update_status = status.to_string();
            true
        }
    }).unwrap_or(false);
    if claimed {
        diag::log_line("updater buttons locked".into());
    }
    claimed
}

/// Update now is the force path: it may claim from the
/// staged/deferred state, but never while already busy.
fn try_lock_updater_force(shared: &Arc<Mutex<Shared>>) -> bool {
    let claimed = shared.lock().map(|mut s| {
        if s.update_busy {
            false
        } else {
            s.update_busy = true;
            s.update_staged = false;
            s.update_status =
                "Downloading and verifying update\u{2026}".into();
            true
        }
    }).unwrap_or(false);
    if claimed {
        diag::log_line("updater buttons locked".into());
    } else {
        diag::log_line(
            "update now deduped: updater already in flight".into());
    }
    claimed
}

/// Diagnostics status line: version + last check + result,
/// shown in the App section and mirrored into the status
/// text so it is visible without opening the Manual.
fn record_check(shared: &Arc<Mutex<Shared>>, result: &str) -> String {
    let when = updater::format_eastern_hm(updater::unix_now());
    if let Ok(mut s) = shared.lock() {
        s.update_last_check = when.clone();
        s.update_last_result = result.to_string();
    }
    format!("v{VERSION} \u{b7} checked {when} \u{b7} {result}")
}

fn defer_reasons(shared: &Arc<Mutex<Shared>>)
    -> updater::DeferReasons {
    updater::DeferReasons {
        audio: audio_is_active(shared),
        fullscreen: updater::fullscreen_other_app(),
    }
}

/// Idle redraw cadence: 33 ms while audio is moving, a
/// screenshot set is running, an update is busy, or the
/// user is interacting; 250 ms when the UI is static and
/// silent (30 -> 4 frames/s, no visual change).
fn repaint_ms(audio_active: bool, busy: bool, interacting: bool)
    -> u64 {
    if audio_active || busy || interacting { 33 } else { 250 }
}

/// Snapshot, install (download+verify, or reuse the staged
/// copy), then exit so the helper can swap standalone + VST3
/// and relaunch. Only returns on failure, with the manual
/// fallback offered.
fn install_and_exit(shared: &Arc<Mutex<Shared>>,
                    params: &Arc<MasteringParams>,
                    info: &updater::ReleaseInfo, why: &str) {
    diag::log_line(format!(
        "update install started ({why}, v{VERSION} -> v{})",
        info.version));
    set_update_state(shared, true, Some(info.clone()),
        "Downloading and verifying update\u{2026}".into());
    write_update_snapshot(params);
    match updater::install_update(info) {
        Ok(()) => {
            diag::log_line(format!(
                "session end: reason=update-install duration={}s; update downloaded and verified (v{}, {}); closing to install",
                diag::session_elapsed_secs(), info.version,
                diag::short_fingerprint(&info.fingerprint())));
            diag::flush_force();
            set_update_state(shared, true, Some(info.clone()),
                "Installing update \u{2014} the app will close and reopen.".into());
            std::thread::sleep(std::time::Duration::from_millis(400));
            // Helper waits for this exit, installs silently
            // and elevated, relaunches.
            std::process::exit(0);
        }
        Err(e) => {
            // Failed verify/install: nothing was swapped, the
            // current version keeps running (the rollback).
            diag::error(format!(
                "update install failed: {e}; staying on v{VERSION}"));
            let line = record_check(shared, "update failed");
            set_update_state(shared, false, Some(info.clone()), format!(
                "{line}: {e} Use Manual to download it yourself."));
        }
    }
}

/// Automatic path, no button press: install now when
/// nothing defers it; otherwise stage the verified installer
/// and install at the next idle moment — audio quiet for a
/// full minute, no fullscreen app — or on the next opening. No
/// rollout delay. Update
/// now stays available and bypasses every deferral.
fn auto_apply_update(shared: &Arc<Mutex<Shared>>,
                     params: &Arc<MasteringParams>,
                     info: updater::ReleaseInfo) {
    let reasons = defer_reasons(shared);
    if !reasons.any() {
        install_and_exit(shared, params, &info, "automatic");
        return;
    }
    set_update_state(shared, true, Some(info.clone()),
        "Update found \u{2014} downloading and verifying\u{2026}".into());
    match updater::stage_update(&info) {
        Ok(_) => {
            diag::log_line(format!(
                "update staged (v{}): deferred because {}; installs at the next idle moment or on next opening",
                info.version, reasons.describe()));
            let line = record_check(shared, &format!(
                "v{} staged ({})", info.version, reasons.describe()));
            if let Ok(mut s) = shared.lock() {
                s.update_busy = false;
                s.update_staged = true;
                s.update_available = Some(info.clone());
                s.update_status = format!(
                    "{line}. It will install automatically at the next idle moment, or on next opening. Update now installs it immediately.");
            }
            diag::log_line(
                "updater buttons stay locked: update staged/deferred, Update now remains available".into());
        }
        Err(e) => {
            diag::error(format!(
                "update staging failed: {e}; staying on v{VERSION}"));
            let line = record_check(shared, "update failed");
            set_update_state(shared, false, Some(info.clone()),
                format!("{line}: {e} Use Manual to download it yourself."));
            return;
        }
    }
    // Idle-moment wait: poll every 10 s (negligible load)
    // until audio has been quiet a full minute and no other
    // deferral applies.
    let mut quiet_since: Option<std::time::Instant> = None;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(10));
        if audio_is_active(shared) {
            quiet_since = None;
            continue;
        }
        let since = *quiet_since
            .get_or_insert_with(std::time::Instant::now);
        if since.elapsed() < updater::STAGED_QUIET {
            continue;
        }
        let reasons = defer_reasons(shared);
        if reasons.any() {
            continue;
        }
        // Claim the install so a manual Update now in the
        // same moment cannot double-start.
        let claimed = shared.lock().map(|mut s| {
            if s.update_busy { false }
            else {
                s.update_busy = true;
                s.update_staged = false;
                true
            }
        }).unwrap_or(false);
        if claimed {
            install_and_exit(shared, params, &info,
                             "staged, idle moment");
        }
        return;
    }
}

/// Reality Shift Mode (Shawn): clever names + space theme on,
/// plain professional (Ozone-style) normal mode off. Persisted;
/// Normal mode is the fresh-install default, while an existing
/// saved preference is respected.
fn parse_rs_mode_pref(saved: Option<&str>) -> bool {
    matches!(saved.map(str::trim), Some(t) if t.eq_ignore_ascii_case("on"))
}

fn read_rs_mode(ctx: &egui::Context) -> bool {
    let rs_id = egui::Id::new("mr_reality_shift_mode");
    ctx.data(|d| d.get_temp::<bool>(rs_id)).unwrap_or_else(|| {
        let saved = std::fs::read_to_string(
            crate::presets::user_preset_dir().parent()
                .map(|p| p.join("reality-shift-mode.txt"))
                .unwrap_or_default()).ok();
        let on = parse_rs_mode_pref(saved.as_deref());
        ctx.data_mut(|d| d.insert_temp(rs_id, on));
        on
    })
}

/// Space-key rescue for text fields (Shawn: advisor question
/// arrived as "Couldsoundabitbrighteronthehighend" — letters
/// typed fine, every space missing). DAWs commonly intercept
/// the spacebar for transport before the plugin window sees
/// WM_CHAR, so egui gets the letters but never a Text(" ")
/// event. Two layers, both only while a text field is focused:
/// 1. A Key::Space press arrived but no space text with it —
///    inject the missing Text(" ").
/// 2. Windows only: poll GetAsyncKeyState(VK_SPACE) for a press
///    edge the host swallowed entirely, but only shortly after
///    real typing activity, so hitting play in the DAW later
///    doesn't type spaces into a still-focused field.
/// Returns true if a space was injected.

/// Advisor Apply (Shawn: "advisor move knobs too?"): the advisor
/// emits a machine-readable ```settings block (id=value lines).
/// Parse + guardrail-clamp to sane ranges; nothing applies
/// without Shawn pressing Apply (Undo snapshot taken first).
fn advisor_clamp(id: &str, v: f32) -> Option<f32> {
    if !v.is_finite() { return None; }
    let (lo, hi) = match id {
        "hpf_freq" => (10.0, 120.0),
        "lowpass_freq" => (4000.0, 20000.0),
        "lowpass_res" => (0.5, 2.0),
        "lowpass_gain" | "input_trim" | "output_gain" => (-12.0, 12.0),
        "eq_amount" => (0.0, 1.0),
        "eq1"|"eq2"|"eq3"|"eq4"|"eq5"|"eq6"|"eq7"|"eq8" => (-6.0, 6.0),
        "mb1_thr"|"mb2_thr"|"mb3_thr"|"mb4_thr"|"bus_thr" => (-40.0, 0.0),
        "mb1_ratio"|"mb2_ratio"|"mb3_ratio"|"mb4_ratio"|"bus_ratio" => (1.0, 6.0),
        "mb1_makeup"|"mb2_makeup"|"mb3_makeup"|"mb4_makeup"|"bus_makeup" => (0.0, 6.0),
        "bus_attack" => (0.1, 100.0),
        "bus_release" => (10.0, 1000.0),
        "clip_drive" => (0.0, 6.0),
        "ceiling" => (-3.0, -0.3),
        "target_lufs" => (-19.0, -9.0),
        _ => return None,
    };
    Some(v.clamp(lo, hi))
}

fn parse_advisor_settings(answer: &str) -> Vec<(String, f32)> {
    let mut out: Vec<(String, f32)> = Vec::new();
    let mut in_block = false;
    for line in answer.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_block = t.contains("settings") && !in_block;
            continue;
        }
        if !in_block { continue; }
        if let Some((id, val)) = t.split_once('=') {
            let id = id.trim().to_string();
            if let Ok(v) = val.trim().trim_end_matches(',').parse::<f32>() {
                if let Some(c) = advisor_clamp(&id, v) {
                    out.retain(|(i, _)| *i != id);
                    out.push((id, c));
                }
            }
        }
    }
    out.truncate(24);
    out
}

/// Plain knob name for an advisor setting id (Shawn: raw ids like
/// hpf_freq / mb1_thr in the proposed list mean nothing). Mode
/// aware for the clever names.
fn advisor_plain_name(id: &str, rs_mode: bool) -> String {
    let band = |n: usize| match n {
        1 => "Low", 2 => "Low-mid", 3 => "High-mid", _ => "High",
    };
    match id {
        "hpf_freq" => "Front End Low cut".into(),
        "lowpass_freq" => "Front End Cut Off".into(),
        "lowpass_res" => "Front End Resonance".into(),
        "lowpass_gain" => "Front End Gain".into(),
        "input_trim" => "Input trim".into(),
        "eq_amount" => "EQ Amount".into(),
        "bus_thr" => "Glue Threshold".into(),
        "bus_ratio" => "Glue Ratio".into(),
        "bus_attack" => "Glue Attack".into(),
        "bus_release" => "Glue Release".into(),
        "bus_makeup" => "Glue Makeup".into(),
        "clip_drive" => if rs_mode { "Pineapple Drive".into() }
                        else { "Soft Clip Drive".into() },
        "ceiling" => "Limiter Ceiling".into(),
        "target_lufs" => "Target loudness".into(),
        "output_gain" => "Output gain".into(),
        _ => {
            if let Some(n) = id.strip_prefix("eq")
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|n| (1..=EQ_BANDS).contains(n)) {
                let f = EQ_FREQS[n - 1];
                let fs = if f >= 1000.0 {
                    format!("{:.0} kHz", f / 1000.0)
                } else { format!("{f:.0} Hz") };
                return format!("EQ band {n} ({fs}) gain");
            }
            for (prefix, label) in [("mb", "Multiband")] {
                if let Some(rest) = id.strip_prefix(prefix) {
                    if let Some((num, kind)) = rest.split_once('_') {
                        if let Ok(n) = num.parse::<usize>() {
                            if (1..=4).contains(&n) {
                                let k = match kind {
                                    "thr" => "Threshold",
                                    "ratio" => "Ratio",
                                    "makeup" => "Makeup",
                                    _ => kind,
                                };
                                return format!(
                                    "{label} {} {k}", band(n));
                            }
                        }
                    }
                }
            }
            id.to_string()
        }
    }
}

/// Value with its unit, rounded the way the knob readouts are.
fn advisor_format_value(id: &str, v: f32) -> String {
    match id {
        "hpf_freq" | "lowpass_freq" => format!("{v:.0} Hz"),
        "bus_attack" | "bus_release" => format!("{v:.0} ms"),
        "bus_ratio" | "mb1_ratio" | "mb2_ratio" | "mb3_ratio"
            | "mb4_ratio" => format!("{v:.1}:1"),
        "target_lufs" => format!("{v:.0} LUFS"),
        "ceiling" => format!("{v:.1} dBTP"),
        "eq_amount" => format!("{:.0} %", v * 100.0),
        "lowpass_res" => format!("{v:.2}"),
        _ => format!("{v:+.1} dB"),
    }
}

/// Answer text for display: the machine-readable settings block
/// is collapsed away (the proposed-changes list below shows it
/// in plain language); the explanation stays.
fn advisor_display_text(answer: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut in_block = false;
    for line in answer.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            if t.contains("settings") && !in_block {
                in_block = true;
                continue;
            }
            if in_block {
                in_block = false;
                continue;
            }
        }
        if !in_block { out.push(line); }
    }
    out.join("\n").trim().to_string()
}

/// Proposals that actually change something (Shawn: unchanged
/// 30 -> 30 rows are noise). Tolerance covers float dust and
/// sub-knob-step nudges.
fn advisor_visible_proposals(
    proposals: &[(String, f32)],
    current: impl Fn(&str) -> Option<f32>,
) -> Vec<(String, f32, Option<f32>)> {
    proposals.iter()
        .map(|(id, v)| (id.clone(), *v, current(id)))
        .filter(|(_, v, cur)| match cur {
            Some(c) => (v - c).abs() > 0.05,
            None => true,
        })
        .collect()
}

fn rescue_space_key(ctx: &egui::Context) -> bool {
    if !ctx.wants_keyboard_input() {
        return false;
    }
    let now = ctx.input(|i| i.time);
    let (has_space_key, has_space_text, has_text) = ctx.input(|i| {
        let mut key = false;
        let mut space_text = false;
        let mut text = false;
        for e in &i.events {
            match e {
                egui::Event::Key { key: egui::Key::Space,
                                   pressed: true, .. } => key = true,
                egui::Event::Text(t) => {
                    text = true;
                    if t.contains(' ') { space_text = true; }
                }
                _ => {}
            }
        }
        (key, space_text, text)
    });
    let activity_id = egui::Id::new("mr_last_typing_at");
    // Clicking into the field counts as activity too, so a
    // leading space right after opening the advisor works.
    let clicked = ctx.input(|i| i.pointer.any_pressed());
    if has_text || clicked {
        ctx.data_mut(|d| d.insert_temp(activity_id, now));
    }
    if has_space_key && !has_space_text {
        ctx.input_mut(|i| i.events.push(egui::Event::Text(" ".into())));
        ctx.data_mut(|d| d.insert_temp(activity_id, now));
        return true;
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        // Physical spacebar state, for hosts that swallow the
        // key event for transport: VK_SPACE on Windows,
        // kVK_Space (0x31) via CoreGraphics on macOS.
        #[cfg(target_os = "windows")]
        let down = {
            extern "system" { fn GetAsyncKeyState(vk: i32) -> i16; }
            (unsafe { GetAsyncKeyState(0x20) }) < 0
        };
        #[cfg(target_os = "macos")]
        let down = {
            #[link(name = "CoreGraphics", kind = "framework")]
            extern "C" {
                fn CGEventSourceKeyState(state: i32, key: u16) -> u8;
            }
            // kCGEventSourceStateCombinedSessionState = 0.
            (unsafe { CGEventSourceKeyState(0, 0x31) }) != 0
        };
        let down_id = egui::Id::new("mr_space_was_down");
        let was_down = ctx.data(|d| d.get_temp::<bool>(down_id))
            .unwrap_or(false);
        ctx.data_mut(|d| d.insert_temp(down_id, down));
        let last_typing = ctx.data(|d| d.get_temp::<f64>(activity_id))
            .unwrap_or(f64::NEG_INFINITY);
        if down && !was_down && !has_space_key && !has_space_text
            && now - last_typing < 15.0 {
            ctx.input_mut(|i| i.events.push(egui::Event::Text(" ".into())));
            ctx.data_mut(|d| d.insert_temp(activity_id, now));
            return true;
        }
        if down {
            // Keep frames coming while held so the release edge
            // (and key repeat via host events) is seen promptly.
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
    false
}

/// Pick an installed advisor model: keep the saved choice if it
/// is installed; otherwise prefer qwen2.5:3b (File Namer AI's
/// model), then any qwen, then the first installed model.
/// Migrates the stale pre-2026-12-16 default "llama3.1" that
/// persisted in advisor-model.txt and 404'd on Ask.
fn pick_advisor_model(saved: &str, installed: &[String]) -> String {
    if installed.is_empty() {
        // Not checked yet: don't trust the stale old default.
        return if saved == "llama3.1" || saved.is_empty() {
            "qwen2.5:3b".to_string()
        } else {
            saved.to_string()
        };
    }
    if installed.iter().any(|m| m == saved) {
        return saved.to_string();
    }
    if let Some(m) = installed.iter().find(|m| *m == "qwen2.5:3b") {
        return m.clone();
    }
    if let Some(m) = installed.iter()
        .find(|m| m.to_lowercase().starts_with("qwen")) {
        return m.clone();
    }
    installed[0].clone()
}

/// Editor session marker: dropping it (editor window closed
/// by the host/standalone) logs the session end. The update
/// install path exits the process directly and logs its own
/// reason instead.
struct EditorSession;
impl Drop for EditorSession {
    fn drop(&mut self) {
        diag::log_line(format!(
            "session end: reason=editor-closed duration={}s",
            diag::session_elapsed_secs()));
        diag::flush_force();
    }
}

pub fn create(
    params: Arc<MasteringParams>,
    shared: Arc<Mutex<Shared>>,
) -> Option<Box<dyn Editor>> {
    diag::init(VERSION);
    diag::log_line(format!("editor opened ({})",
        if shared.lock().map(|s| s.standalone).unwrap_or(false) {
            "standalone" } else { "plugin" }));
    let editor_state = params.editor_state.clone();
    {
        // Automatic update thread, standalone only (the VST3
        // never checks, downloads, or self-swaps): check on
        // opening, then every UPDATE_CHECK_INTERVAL while the
        // app stays open, installing with no button press.
        // Once per app opening even if the editor is recreated;
        // the thread sleeps between checks, so the cost is one
        // small request per interval. A failure note left by a
        // previous install helper (UAC declined, VST3 locked
        // by a DAW) is shown on the first check instead of
        // silence. Manual buttons remain fully functional.
        let should_check = shared.lock().map(|mut s| {
            if s.standalone && !s.update_check_started {
                s.update_check_started = true;
                true
            } else {
                false
            }
        }).unwrap_or(false);
        if should_check {
            let shared2 = shared.clone();
            let params2 = params.clone();
            std::thread::spawn(move || {
                let mut first = true;
                let mut last_lr_log: Option<i64> = None;
                let mut cycle: u64 = 0;
                loop {
                    let when = if first { "on opening" } else { "periodic" };
                    // A manual check/install already running
                    // owns this round; it auto-applies too.
                    // Claim the lock for the whole check so
                    // the buttons disable while it runs and a
                    // manual press cannot double-check.
                    let busy = !try_lock_updater(&shared2,
                        "Checking for updates\u{2026}");
                    if busy {
                        // Manual check/install in flight owns
                        // this round; log the dedupe instead of
                        // silently skipping or double-checking.
                        diag::log_line(format!(
                            "update check ({when}) deduped: \
                             manual check/install in flight \
                             catalog_age_s={} \
                             last_success_epoch={}",
                            updater::catalog_age_secs()
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| "unknown".into()),
                            updater::catalog_last_success_epoch()));
                    }
                    if !busy {
                        // Reconcile the previous install before
                        // reporting anything: installed_fp ==
                        // pending_fp means it landed, so a
                        // leftover failure note is stale (a
                        // second instance raced the helper) —
                        // clear it as success, with no failure
                        // status and no diagnostics export.
                        let failure = if first {
                            match updater::reconcile_previous_install() {
                                updater::PreviousInstall::Landed(fp) => {
                                    diag::log_line(format!(
                                        "previous update install landed \
                                         (installed_fp == pending_fp, {}); \
                                         pending record and any stale \
                                         failure note cleared, no \
                                         diagnostics export",
                                        diag::short_fingerprint(&fp)));
                                    None
                                }
                                updater::PreviousInstall::Failed(note) =>
                                    Some(note),
                                updater::PreviousInstall::None => None,
                            }
                        } else {
                            None
                        };
                        if let Some(note) = &failure {
                            diag::error(format!(
                                "previous update install failed: {note}"));
                            // A failed update leaves a
                            // timestamped diagnostic export in
                            // Downloads to upload, like a
                            // crash log.
                            let _ = diag::export_to_downloads(
                                VERSION,
                                "previous update install failed");
                        }
                        // Launching Reality catalog authority:
                        // a fresh published state covering this
                        // app as current/owed owns the catalog,
                        // so this background check skips GitHub.
                        // Absent/stale/unknown defers nothing.
                        // Explicit Check / Reinstall presses
                        // never come through here and always
                        // ask GitHub.
                        let deferred = updater::lr_deferral(VERSION);
                        if let Some(deferral) = &deferred {
                            let now = updater::unix_now();
                            if updater::lr_log_due(last_lr_log, now) {
                                last_lr_log = Some(now);
                                diag::log_line(format!(
                                    "update check ({when}): deferred to \
                                     Launching Reality catalog \
                                     (state={}, latest={}, \
                                     generated_age_s={}, \
                                     catalog_age_s={}); skipping \
                                     GitHub check",
                                    deferral.update_state,
                                    deferral.latest_version.as_deref()
                                        .unwrap_or("unknown"),
                                    deferral.generated_age_secs,
                                    deferral.catalog_age_secs));
                            }
                            let line = record_check(&shared2,
                                if deferral.update_state == "owed" {
                                    "update owed (Launching Reality)"
                                } else {
                                    "up to date (Launching Reality)"
                                });
                            set_update_state(&shared2, false, None,
                                failure.clone().unwrap_or(line));
                        }
                        if deferred.is_none() {
                        diag::log_line(format!(
                            "update check ({when}): started"));
                        match updater::check_for_update(VERSION) {
                            Ok(outcome) if outcome.available() => {
                                diag::log_line(format!(
                                    "update check ({when}): update available (latest v{}, {})",
                                    outcome.info.version,
                                    diag::short_fingerprint(&outcome.info.fingerprint())));
                                // Rolled-back exact build, or a
                                // declined install within a day:
                                // hold the automatic install
                                // (no crash loop, no UAC nag)
                                // and offer Update now instead.
                                // The manual Check button and
                                // Reinstall / patch bypass this.
                                if let Some(reason) =
                                    updater::auto_install_blocked(
                                        &outcome.info)
                                {
                                    diag::log_line(format!(
                                        "update held: {reason}"));
                                    let line = record_check(
                                        &shared2, "update held");
                                    let status = match failure {
                                        Some(note) =>
                                            format!("{note} {reason}"),
                                        None =>
                                            format!("{line}: {reason}"),
                                    };
                                    set_update_state(&shared2, false,
                                        Some(outcome.info), status);
                                } else {
                                    auto_apply_update(&shared2,
                                        &params2, outcome.info);
                                }
                            }
                            Ok(outcome) => {
                                diag::log_line(format!(
                                    "update check ({when}): up to date (latest v{}, {})",
                                    outcome.info.version,
                                    diag::short_fingerprint(&outcome.info.fingerprint())));
                                updater::clear_staged();
                                let line = record_check(&shared2,
                                    "up to date");
                                set_update_state(&shared2, false,
                                    None,
                                    failure.unwrap_or(line));
                            }
                            Err(e) => {
                                diag::log_line(format!(
                                    "update check ({when}) failed (offline?): {e}"));
                                // Offline is not an error worth
                                // nagging about; only a leftover
                                // failure note from a real
                                // install attempt shows.
                                let line = record_check(&shared2,
                                    "check failed (offline?)");
                                if let Some(note) = failure {
                                    set_update_state(&shared2, false,
                                        None, note);
                                } else if first {
                                    set_update_state(&shared2, false,
                                        None, line);
                                } else {
                                    // Terminal: unlock with the
                                    // reason even though the
                                    // status line stays quiet.
                                    let status = shared2.lock()
                                        .map(|s| s.update_status.clone())
                                        .unwrap_or_default();
                                    set_update_state(&shared2, false,
                                        None, status);
                                }
                            }
                        }
                        }
                    }
                    first = false;
                    cycle = cycle.wrapping_add(1);
                    // Sleep until the next periodic check in
                    // one-minute chunks, completing a pending
                    // VST3 swap (DAW had the plugin loaded
                    // during the update) at the first safe
                    // moment. One registry/file probe a
                    // minute: negligible load. The interval
                    // carries up to ~5 minutes of jitter so
                    // the fleet does not check in lockstep.
                    let interval = updater::jittered_periodic_interval(
                        (std::process::id() as u64)
                            .wrapping_mul(2_654_435_761)
                            ^ (updater::unix_now() as u64)
                            ^ cycle.wrapping_mul(0x9E37_79B9));
                    debug_assert!(
                        interval >= updater::UPDATE_CHECK_INTERVAL);
                    let mut waited = std::time::Duration::ZERO;
                    while waited < interval {
                        if let Some(status) =
                            updater::complete_pending_vst3_swap() {
                            let line = record_check(&shared2, &status);
                            if let Ok(mut s) = shared2.lock() {
                                if !s.update_busy {
                                    s.update_status = line;
                                }
                            }
                        }
                        std::thread::sleep(
                            std::time::Duration::from_secs(60));
                        waited += std::time::Duration::from_secs(60);
                    }
                }
            });
        }
    }
    create_egui_editor(
        editor_state,
        EditorSession,
        |_, _| {},
        move |ctx, setter, _state| {
            // Drain the diagnostics ring/queue to disk (UI
            // thread only; throttled, no-op when empty).
            diag::flush();
            // Diagnostics state changes only (no per-frame
            // logging): wake/stall gaps, DPI scale, focus,
            // offline-render transitions, and the effective
            // room/codec/A-B states (toggles, automation, and
            // preset loads all land here).
            {
                let now = ctx.input(|i| i.time);
                let gap_id = egui::Id::new("mr_diag_last_frame");
                // UI freeze watchdog, standalone editor only:
                // this closure is the UI thread (never the
                // audio thread), and a hidden VST3 editor in a
                // DAW legitimately goes frameless for minutes,
                // so the plugin gets no stall lines.
                let standalone_now = shared.lock()
                    .map(|s| s.standalone).unwrap_or(false);
                if standalone_now {
                    if let Some(prev) =
                        ctx.data(|d| d.get_temp::<f64>(gap_id))
                    {
                        let wd_id =
                            egui::Id::new("mr_diag_stall_watchdog");
                        let mut watchdog = ctx.data(|d| d
                            .get_temp::<diag::FrameStallWatchdog>(
                                wd_id))
                            .unwrap_or_default();
                        if let Some(line) =
                            watchdog.observe(now - prev, now)
                        {
                            diag::log_line(line);
                        }
                        ctx.data_mut(|d|
                            d.insert_temp(wd_id, watchdog));
                    }
                }
                ctx.data_mut(|d| d.insert_temp(gap_id, now));
                let scale = ctx.pixels_per_point();
                let scale_id = egui::Id::new("mr_diag_scale");
                match ctx.data(|d| d.get_temp::<f32>(scale_id)) {
                    None => {
                        let screen = ctx.screen_rect();
                        diag::log_line(format!(
                            "editor display: scale {scale:.2}, window {:.0}x{:.0}pt",
                            screen.width(), screen.height()));
                    }
                    Some(prev) if (scale - prev).abs() > 0.01 => {
                        let screen = ctx.screen_rect();
                        diag::log_line(format!(
                            "display scale {prev:.2} -> {scale:.2}, window {:.0}x{:.0}pt",
                            screen.width(), screen.height()));
                    }
                    _ => {}
                }
                ctx.data_mut(|d| d.insert_temp(scale_id, scale));
                let focused = ctx.input(|i| i.viewport().focused);
                let focus_id = egui::Id::new("mr_diag_focused");
                let prev_focus = ctx.data(|d| d.get_temp::<bool>(focus_id));
                if let (Some(f), Some(pf)) = (focused, prev_focus) {
                    if f != pf {
                        diag::log_line(format!("editor focus {}",
                            if f { "gained" } else { "lost" }));
                    }
                }
                if let Some(f) = focused {
                    ctx.data_mut(|d| d.insert_temp(focus_id, f));
                }
                let (offline_now, ref_loaded) = shared.lock()
                    .map(|sh| (sh.offline, sh.reference.is_some()))
                    .unwrap_or((false, false));
                let state = (offline_now,
                    params.room_on.value() && !offline_now,
                    params.codec_on.value() && !offline_now,
                    params.ab_ref.value());
                let state_id = egui::Id::new("mr_diag_state");
                if let Some(prev) = ctx.data(|d|
                    d.get_temp::<(bool, bool, bool, bool)>(state_id)) {
                    if prev.0 != state.0 {
                        if state.0 {
                            ctx.data_mut(|d| d.insert_temp(
                                egui::Id::new("mr_offline_since"),
                                now));
                            diag::log_line(
                                "host mode: offline render (room corrector + codec preview bypassed, learning frozen)".into());
                        } else {
                            diag::log_line(format!(
                                "host mode: realtime (offline render lasted {:.1}s)",
                                elapsed_since(ctx,
                                    "mr_offline_since")));
                        }
                    }
                    if prev.1 != state.1 {
                        diag::log_line(format!("room corrector {}",
                            if state.1 { "active (monitor only)" }
                            else if params.room_on.value() {
                                "bypassed (offline render)" }
                            else { "off" }));
                    }
                    if prev.2 != state.2 {
                        diag::log_line(format!("codec preview {}",
                            if state.2 { "active (monitor only)" }
                            else if params.codec_on.value() {
                                "bypassed (offline render)" }
                            else { "off" }));
                    }
                    if prev.3 != state.3 {
                        diag::log_line(format!("A/B reference {} (reference {})",
                            if state.3 { "on" } else { "off" },
                            if ref_loaded { "loaded" } else { "not loaded" }));
                    }
                }
                ctx.data_mut(|d| d.insert_temp(state_id, state));
                // Screen enter + overlay mismatch: Advisor and
                // Manual are one-at-a-time overlays over main.
                let advisor_open = ctx.data(|d| d.get_temp::<bool>(
                    egui::Id::new("mr_advisor_open"))).unwrap_or(false);
                let manual_open = ctx.data(|d| d.get_temp::<bool>(
                    egui::Id::new("mr_manual_open"))).unwrap_or(false);
                let (screen, mismatch) =
                    overlay_screen(advisor_open, manual_open);
                let screen_id = egui::Id::new("mr_diag_screen");
                let prev_screen = ctx.data(|d|
                    d.get_temp::<&'static str>(screen_id));
                if prev_screen != Some(screen) {
                    diag::log_line(format!(
                        "nav enter: {} -> {screen}",
                        prev_screen.unwrap_or("start")));
                    if mismatch {
                        diag::log_line(
                            "WARNING: nav mismatch: advisor and manual overlays both open".into());
                    }
                    ctx.data_mut(|d| d.insert_temp(screen_id, screen));
                }
            }
            // Restore the pre-update parameter snapshot once,
            // standalone only: an automatic install restart
            // must not lose unsaved knob settings.
            {
                let done_id = egui::Id::new("mr_update_snapshot_done");
                if !ctx.data(|d| d.get_temp::<bool>(done_id))
                    .unwrap_or(false) {
                    ctx.data_mut(|d| d.insert_temp(done_id, true));
                    let standalone_now = shared.lock()
                        .map(|s| s.standalone).unwrap_or(false);
                    if standalone_now {
                        // Editor is up: this launch survived,
                        // so the crash-on-first-launch guard
                        // stands down.
                        updater::clear_first_launch_marker();
                        // Dismissible changelog note, once,
                        // after an update changed the version.
                        if let Some(previous) =
                            updater::take_changelog_note(VERSION) {
                            diag::log_line(format!(
                                "updated from v{previous} to v{VERSION}; changelog note shown"));
                            if let Ok(mut s) = shared.lock() {
                                s.changelog_note = Some(previous);
                            }
                        }
                        if let Some(snap) = take_update_snapshot() {
                            apply_preset(setter, &params, &snap);
                            // apply_preset preserves the session
                            // switches as they are now; a restore
                            // wants them as they were saved.
                            if let Some(on) = snap.bools.get("auto_on") {
                                setter.begin_set_parameter(&params.auto_on);
                                setter.set_parameter(&params.auto_on, *on);
                                setter.end_set_parameter(&params.auto_on);
                            }
                            if let Some(on) =
                                snap.bools.get("auto_loudness_on") {
                                setter.begin_set_parameter(
                                    &params.auto_loudness_on);
                                setter.set_parameter(
                                    &params.auto_loudness_on, *on);
                                setter.end_set_parameter(
                                    &params.auto_loudness_on);
                            }
                            if let Some(gain) =
                                snap.values.get("output_gain") {
                                setter.begin_set_parameter(
                                    &params.output_gain);
                                setter.set_parameter(
                                    &params.output_gain, *gain);
                                setter.end_set_parameter(
                                    &params.output_gain);
                            }
                            diag::log_line(
                                "update: parameter snapshot restored"
                                    .into());
                            if let Ok(mut s) = shared.lock() {
                                s.status =
                                    "Settings restored after update."
                                        .into();
                            }
                        }
                    }
                }
            }
            // Reality Shift Mode read first so the whole frame
            // (visuals included) uses one consistent theme.
            let rs_mode_top = read_rs_mode(ctx);
            set_rs_mode(rs_mode_top);
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = bg();
            visuals.window_fill = if rs() { PANEL_BOT }
                else { egui::Color32::from_rgb(30, 33, 37) };
            visuals.widgets.noninteractive.fg_stroke.color = STAR;
            visuals.selection.bg_fill = accent();
            if !rs() {
                // Ozone-style widget surfaces: neutral charcoal,
                // hairline borders, teal only for active states.
                visuals.widgets.inactive.bg_fill =
                    egui::Color32::from_rgb(42, 46, 51);
                visuals.widgets.inactive.bg_stroke =
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(62, 68, 75));
                visuals.widgets.hovered.bg_fill =
                    egui::Color32::from_rgb(52, 57, 63);
                visuals.widgets.active.bg_fill = accent();
                visuals.extreme_bg_color =
                    egui::Color32::from_rgb(22, 24, 27);
            }
            ctx.set_visuals(visuals);
            ctx.style_mut(|style| {
                style.spacing.item_spacing = egui::vec2(6.0, 4.0);
            });
            // Spacebar rescue: DAW transport interception eats
            // spaces typed into advisor/preset/model fields.
            rescue_space_key(ctx);

            let screenshot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = screenshot {
                let [w, h] = image.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in &image.pixels {
                    rgba.extend_from_slice(&px.to_array());
                }
                let path = updater::downloads_dir().join("mastering-reality.png");
                let msg = match updater::save_png_rgba(&path, w as u32, h as u32, &rgba) {
                    Ok(()) => format!("Saved {} to Downloads.", path.file_name().unwrap().to_string_lossy()),
                    Err(e) => { diag::error(format!("screenshot failed: {e}"));
                        format!("Screenshot failed: {e}") }
                };
                if let Ok(mut s) = shared.lock() { s.status = msg; }
            }

            let snap = {
                let s = shared.lock().unwrap();
                (s.momentary, s.short_term, s.integrated, s.true_peak,
                 s.limiter_gr, s.bus_gr, s.mb_gr, s.input_curve,
                 s.input_analyzed,
                 s.reference.as_ref().map(|r| (r.name.clone(), r.curve, r.integrated_lufs, r.band_dynamics, r.true_peak_db)),
                 s.input_band_dynamics,
                 s.auto_eq, s.status.clone(), s.update_status.clone(), s.standalone,
                 s.update_available.clone(), s.update_busy,
                 s.update_staged,
                 s.update_last_check.clone(), s.update_last_result.clone(),
                 s.changelog_note.clone(),
                 s.live_spectrum, s.live_modes, s.recent_lufs, s.input_peak_db, s.input_rms_db, s.correlation,
                 s.live_input_peak_db, s.live_input_rms_db)
            };
            let (momentary, short_term, integrated, true_peak, lim_gr, bus_gr,
                 mb_gr, input_curve, analyzed, reference, input_dyn, auto_eq, status,
                 update_status, standalone, update_available, update_busy,
                 update_staged,
                 update_last_check, update_last_result, changelog_note,
                 live_spectrum, live_modes, recent_lufs,
                 input_peak_db, _input_rms_db, correlation,
                 live_input_peak_db, live_input_rms_db) = snap;
            // Keep the health line's update status current
            // even for direct status assignments.
            diag::set_update_status(&update_status);

            // Screenshot set state machine (Shawn: capture every
            // aspect incl. advisor + manual): stage 1 main,
            // 2 advisor, 3 manual, then restore previous overlay
            // state. Each stage sets its overlay, waits for the
            // repaint to settle (time + frames), grabs pixels
            // SYNCHRONOUSLY, and only then advances — capturing
            // on a thread raced the overlay switch and all
            // three files showed the Advisor. PNG encode/write
            // still runs off-thread with the grabbed buffer.
            {
                let stage_id = egui::Id::new("mr_shot_stage");
                let stage = ctx.data(|d| d.get_temp::<u8>(stage_id))
                    .unwrap_or(0);
                if stage > 0 {
                    let at_id = egui::Id::new("mr_shot_at");
                    let frames_id = egui::Id::new("mr_shot_frames");
                    let at = ctx.data(|d| d.get_temp::<f64>(at_id))
                        .unwrap_or(0.0);
                    let frames = ctx.data(|d| d.get_temp::<u32>(frames_id))
                        .unwrap_or(0) + 1;
                    ctx.data_mut(|d| d.insert_temp(frames_id, frames));
                    let now = ctx.input(|i| i.time);
                    if shot_ready(now - at, frames) {
                        if let Some((name, _, _)) = shot_stage_view(stage) {
                            // Grab pixels NOW, before any overlay
                            // change below can repaint.
                            match updater::capture_foreground_rgba() {
                                Ok((w, h, rgba)) => {
                                    let shared2 = shared.clone();
                                    let name_owned = name.to_string();
                                    std::thread::spawn(move || {
                                        let path = updater::downloads_dir()
                                            .join(&name_owned);
                                        if let Err(e) = updater::save_png_rgba(
                                            &path, w, h, &rgba) {
                                            diag::error(format!(
                                                "screenshot save failed: {e}"));
                                            if let Ok(mut s) = shared2.lock() {
                                                s.status = format!(
                                                    "Screenshot failed: {e}");
                                            }
                                        }
                                    });
                                }
                                Err(e) => {
                                    diag::error(format!(
                                        "screenshot capture failed: {e}"));
                                    if let Ok(mut s) = shared.lock() {
                                        s.status = format!(
                                            "Screenshot failed: {e}");
                                    }
                                }
                            }
                        }
                        let next = stage + 1;
                        ctx.data_mut(|d| {
                            d.insert_temp(at_id, now);
                            d.insert_temp(frames_id, 0u32);
                            if let Some((_, adv, man)) =
                                shot_stage_view(next) {
                                d.insert_temp(stage_id, next);
                                d.insert_temp(egui::Id::new("mr_advisor_open"), adv);
                                d.insert_temp(egui::Id::new("mr_manual_open"), man);
                            } else {
                                d.insert_temp(stage_id, 0u8);
                                // Restore previous overlay state.
                                let pa = d.get_temp::<bool>(
                                    egui::Id::new("mr_shot_prev_advisor"))
                                    .unwrap_or(false);
                                let pm = d.get_temp::<bool>(
                                    egui::Id::new("mr_shot_prev_manual"))
                                    .unwrap_or(false);
                                d.insert_temp(egui::Id::new("mr_advisor_open"), pa);
                                d.insert_temp(egui::Id::new("mr_manual_open"), pm);
                            }
                        });
                        if next > 3 {
                            if let Ok(mut s) = shared.lock() {
                                s.status = "Saved mastering-reality.png, mastering-reality-advisor.png, mastering-reality-manual.png to Downloads.".into();
                            }
                        }
                    }
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(50));
                }
            }

            // ---- Interstellar Auto engine (one switch, Shawn 2026-12-16) ----
            // Interstellar Auto on: reference EQ match (if loaded+analyzed) +
            // multiband/glue auto-suggest, re-applied smoothly every
            // 0.8s as analysis refines (lerped, deadbanded — no
            // zipper/jitter). Touching an auto-controlled knob (or
            // loading a preset) disengages Interstellar Auto; settings stay.
            // EQ nodes + Amount are fine-tune and never disengage.
            // Auto loudness on: output gain maintained to hit the
            // LUFS target; touching Output gain disengages it.
            {
                // Target LUFS: platform detents only (verified
                // 2026 targets) — snap to nearest of -19 Spotify
                // Quiet, -16 Apple Music, -15 Deezer, -14
                // Spotify/YouTube/Amazon/Tidal, -11 Spotify Loud,
                // -9 CD/club. Default -14.
                const LUFS_DETENTS: [f32; 6] =
                    [-19.0, -16.0, -15.0, -14.0, -11.0, -9.0];
                let t = params.target_lufs.value();
                let snapped = *LUFS_DETENTS.iter()
                    .min_by(|a, b| (t - **a).abs()
                        .partial_cmp(&(t - **b).abs())
                        .unwrap_or(std::cmp::Ordering::Equal))
                    .unwrap_or(&-14.0);
                if (t - snapped).abs() > 0.001 {
                    setter.begin_set_parameter(&params.target_lufs);
                    setter.set_parameter(&params.target_lufs, snapped);
                    setter.end_set_parameter(&params.target_lufs);
                }
                // Platform fade text when target changes.
                {
                    let now_t = ctx.input(|i| i.time);
                    let prev_id = egui::Id::new("mr_target_prev");
                    let prev = ctx.data(|d| d.get_temp::<f32>(prev_id));
                    if prev.map(|v| (v - snapped).abs() > 0.01)
                        .unwrap_or(false) {
                        ctx.data_mut(|d| d.insert_temp(
                            egui::Id::new("mr_target_changed_at"), now_t));
                    }
                    ctx.data_mut(|d| d.insert_temp(prev_id, snapped));
                }
                let now = ctx.input(|i| i.time);
                // Offline render: freeze all learning (locked/
                // current values apply fixed, like room corrector
                // auto-bypass). Learning only advances realtime.
                let offline = shared.lock().map(|sh| sh.offline).unwrap_or(false);
                let auto_on = params.auto_on.value() && !offline;
                let prev_id = egui::Id::new("mr_auto_prev");
                let prev_on = ctx.data(|d| d.get_temp::<bool>(prev_id))
                    .unwrap_or(false);
                let track_id = egui::Id::new("mr_auto_tracked");
                let mut tracked = ctx.data(|d| d.get_temp::<Vec<f32>>(track_id))
                    .unwrap_or_default();
                let comp_params: [&FloatParam; 15] = [
                    &params.mb1_thr, &params.mb1_ratio,
                    &params.mb2_thr, &params.mb2_ratio,
                    &params.mb3_thr, &params.mb3_ratio,
                    &params.mb4_thr, &params.mb4_ratio,
                    &params.bus_thr, &params.bus_ratio,
                    &params.mb1_makeup, &params.mb2_makeup,
                    &params.mb3_makeup, &params.mb4_makeup,
                    &params.bus_makeup];
                // Manual-touch detection must ignore Interstellar Auto's own
                // changes: the host applies parameter sets with
                // lag, so value() can read stale right after a
                // tick (same false-trigger class as auto loudness
                // turning itself off). Grace period after each
                // tick, wider tolerance, sustained mismatch.
                let auto_last_tick = ctx.data(|d| d.get_temp::<f64>(
                    egui::Id::new("mr_auto_tick"))).unwrap_or(0.0);
                let auto_hits_id = egui::Id::new("mr_auto_manual_hits");
                let mut auto_hits = ctx.data(|d|
                    d.get_temp::<u8>(auto_hits_id)).unwrap_or(0);
                let auto_mismatch = auto_on && tracked.len() == 15
                    && now - auto_last_tick > 1.2
                    && comp_params.iter().zip(&tracked)
                        .any(|(p, t)| (p.value() - t).abs() > 0.15);
                if auto_mismatch { auto_hits = auto_hits.saturating_add(1); }
                else { auto_hits = 0; }
                ctx.data_mut(|d| d.insert_temp(auto_hits_id, auto_hits));
                if auto_mismatch && auto_hits >= 3 {
                    setter.begin_set_parameter(&params.auto_on);
                    setter.set_parameter(&params.auto_on, false);
                    setter.end_set_parameter(&params.auto_on);
                    tracked.clear();
                    ctx.data_mut(|d| d.insert_temp(auto_hits_id, 0u8));
                    diag::log_line(format!(
                        "{} off: manual knob touch during learning", auto_name()));
                    if let Ok(mut s) = shared.lock() {
                        s.status = format!("{} off — manual control. Settings stay where they are.", auto_name());
                    }
                } else if auto_on {
                    // Learn-then-lock (Shawn): Interstellar Auto refines while
                    // learning; when analysis has run long enough
                    // and targets are stable, it locks settings
                    // and switches itself OFF.
                    let learn_id = egui::Id::new("mr_auto_learn_start");
                    if !prev_on {
                        ctx.data_mut(|d| {
                            d.insert_temp(learn_id, now);
                            d.insert_temp(egui::Id::new("mr_done_auto"), false);
                        });
                        ctx.data_mut(|d| d.insert_temp(
                            egui::Id::new("mr_auto_stable"), 0u8));
                    }
                    let tick_id = egui::Id::new("mr_auto_tick");
                    let last = ctx.data(|d| d.get_temp::<f64>(tick_id))
                        .unwrap_or(0.0);
                    if !prev_on || now - last >= 0.3 {
                        ctx.data_mut(|d| d.insert_temp(tick_id, now));
                        let first = !prev_on;
                        // EQ match toward the reference: learned
                        // correction OVERRIDES manual node gains
                        // live (Shawn) — nodes move from wherever
                        // he set them; Undo preserves his settings.
                        if let Some((_, ref_curve, _, _, _)) = &reference {
                            if analyzed {
                                let suggestion = suggest_eq(&input_curve, ref_curve);
                                apply_eq_override(setter, &params, &shared,
                                    &suggestion, if first { 0.6 } else { 0.3 });
                            }
                        }
                        // Multiband + glue targets.
                        let pairs = [(input_curve[0], input_curve[1]),
                                     (input_curve[2], input_curve[3]),
                                     (input_curve[4], input_curve[5]),
                                     (input_curve[6], input_curve[7])];
                        let mut targets = [0.0f32; 15];
                        for band in 0..4 {
                            let mut stats = BandStats::default();
                            if analyzed && input_dyn[band].0 > -69.0 {
                                stats.rms_db = input_dyn[band].0;
                                stats.peak_db = input_dyn[band].1;
                            } else {
                                stats.peak_db = -6.0 + pairs[band].0.max(pairs[band].1);
                                stats.rms_db = stats.peak_db - 12.0;
                            }
                            let (thr, ratio, _, _) = match &reference {
                                Some((_, _, _, ref_dyn, _)) =>
                                    suggest_comp_ref(&stats, ref_dyn[band], band),
                                None => suggest_comp(&stats, band),
                            };
                            targets[band * 2] = thr;
                            targets[band * 2 + 1] = ratio;
                            // Makeup ≈ expected average GR so
                            // perceived volume is preserved.
                            let peak = if analyzed && input_dyn[band].1 > -69.0 {
                                input_dyn[band].1
                            } else { stats.peak_db };
                            targets[10 + band] = ((peak - thr).max(0.0)
                                * (1.0 - 1.0 / ratio.max(1.0)) * 0.5)
                                .clamp(0.0, 3.0);
                        }
                        let (gthr, gratio) = match &reference {
                            Some((_, _, ref_lufs, _, ref_peak))
                                if integrated > -60.0 => {
                                let diff = ((true_peak - integrated)
                                    - (ref_peak - ref_lufs)).clamp(-8.0, 8.0);
                                (((integrated + 3.0) - diff * 0.25).clamp(-40.0, -6.0),
                                 (1.8 + diff * 0.07).clamp(1.2, 2.5))
                            }
                            _ => ((integrated + 3.0).clamp(-40.0, -6.0), 1.8),
                        };
                        targets[8] = gthr;
                        targets[9] = gratio;
                        targets[14] = ((integrated + 6.0 - gthr).max(0.0)
                            * (1.0 - 1.0 / gratio.max(1.0)) * 0.4)
                            .clamp(0.0, 2.5);
                        let lerp = if first { 0.6 } else { 0.25 };
                        tracked = comp_params.iter().zip(&targets)
                            .map(|(p, t)| {
                                let cur = p.value();
                                let next = cur + (t - cur) * lerp;
                                if (next - cur).abs() > 0.02 {
                                    setter.begin_set_parameter(*p);
                                    setter.set_parameter(*p, next);
                                    setter.end_set_parameter(*p);
                                    next
                                } else { cur }
                            }).collect();
                        // Settled? >=20 s learning, analyzed, and
                        // targets barely moved for 3 ticks.
                        {
                            let prev_targets_id = egui::Id::new("mr_auto_prev_targets");
                            let prev_targets = ctx.data(|d|
                                d.get_temp::<[f32; 15]>(prev_targets_id));
                            let stable_id = egui::Id::new("mr_auto_stable");
                            let mut stable = ctx.data(|d|
                                d.get_temp::<u8>(stable_id)).unwrap_or(0);
                            if let Some(pt) = prev_targets {
                                let max_move = targets.iter().zip(&pt)
                                    .map(|(a, b)| (a - b).abs())
                                    .fold(0.0f32, f32::max);
                                if max_move < 0.1 { stable = stable.saturating_add(1); }
                                else { stable = 0; }
                            }
                            ctx.data_mut(|d| {
                                d.insert_temp(prev_targets_id, targets);
                                d.insert_temp(stable_id, stable);
                            });
                            let learn_start = ctx.data(|d| d.get_temp::<f64>(
                                egui::Id::new("mr_auto_learn_start")))
                                .unwrap_or(now);
                            if analyzed && now - learn_start >= 20.0 && stable >= 3 {
                                setter.begin_set_parameter(&params.auto_on);
                                setter.set_parameter(&params.auto_on, false);
                                setter.end_set_parameter(&params.auto_on);
                                // Sequenced Auto Loudness (Shawn):
                                // Full/Interstellar Auto also runs
                                // loudness, but only AFTER EQ/comp
                                // settle — learning loudness while
                                // the chain is still changing would
                                // chase a moving target.
                                setter.begin_set_parameter(&params.auto_loudness_on);
                                setter.set_parameter(&params.auto_loudness_on, true);
                                setter.end_set_parameter(&params.auto_loudness_on);
                                diag::log_line(format!(
                                    "{} locked after {:.1}s learning (integrated {:.1} LUFS, true peak {:.1} dBTP); Auto Loudness learning started",
                                    auto_name(), now - learn_start,
                                    integrated, true_peak));
                                if let Ok(mut sh) = shared.lock() {
                                    sh.status = format!("{} locked — EQ + compressors fixed. Auto Loudness now learning to target.", auto_name());
                                }
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_done_auto"), true));
                            }
                        }
                        if first {
                            diag::log_line(format!(
                                "{} learning started (reference {})", auto_name(),
                                if reference.is_some() { "loaded" } else { "none" }));
                            if let Ok(mut s) = shared.lock() {
                                s.status = if reference.is_some() {
                                    format!("{} on — matching EQ + dynamics to the reference; Auto Loudness follows after lock. Touch a compressor knob to take manual control.", auto_name())
                                } else {
                                    format!("{} on — dialing multiband + glue from your track; Auto Loudness follows after lock. Load a reference for EQ match too.", auto_name())
                                };
                            }
                        }
                    }
                }
                if !auto_on { tracked.clear(); }
                ctx.data_mut(|d| {
                    d.insert_temp(prev_id, auto_on);
                    d.insert_temp(track_id, tracked);
                });

                // Individual section learn-then-settle (Shawn:
                // bring back Auto match / Auto suggest; "all
                // should just auto learn when it should settle").
                // Each button learns during playthrough, applies
                // suggestions smoothly, and locks (button off +
                // status) once analysis is stable >=15 s. Same
                // targets/tuning as big Interstellar Auto; absolute/idempotent.
                {
                    let pairs = [(input_curve[0], input_curve[1]),
                                 (input_curve[2], input_curve[3]),
                                 (input_curve[4], input_curve[5]),
                                 (input_curve[6], input_curve[7])];
                    let band_target = |band: usize| -> (f32, f32, f32) {
                        let mut stats = BandStats::default();
                        if analyzed && input_dyn[band].0 > -69.0 {
                            stats.rms_db = input_dyn[band].0;
                            stats.peak_db = input_dyn[band].1;
                        } else {
                            stats.peak_db = -6.0 + pairs[band].0.max(pairs[band].1);
                            stats.rms_db = stats.peak_db - 12.0;
                        }
                        let (thr, ratio, _, _) = match &reference {
                            Some((_, _, _, ref_dyn, _)) =>
                                suggest_comp_ref(&stats, ref_dyn[band], band),
                            None => suggest_comp(&stats, band),
                        };
                        let peak = if analyzed && input_dyn[band].1 > -69.0 {
                            input_dyn[band].1
                        } else { stats.peak_db };
                        let makeup = ((peak - thr).max(0.0)
                            * (1.0 - 1.0 / ratio.max(1.0)) * 0.5).clamp(0.0, 3.0);
                        (thr, ratio, makeup)
                    };
                    // (state key, display name)
                    for key in ["eq", "mb", "glue"] {
                        let on_id = egui::Id::new(format!("mr_learn_{key}"));
                        let on = ctx.data(|d| d.get_temp::<bool>(on_id))
                            .unwrap_or(false);
                        if !on || offline { continue; }
                        let start_id = egui::Id::new(format!("mr_learn_{key}_start"));
                        let start = ctx.data(|d| d.get_temp::<f64>(start_id))
                            .unwrap_or(now);
                        let tick_id = egui::Id::new(format!("mr_learn_{key}_tick"));
                        let last = ctx.data(|d| d.get_temp::<f64>(tick_id))
                            .unwrap_or(0.0);
                        if now - last < 0.3 { continue; }
                        ctx.data_mut(|d| d.insert_temp(tick_id, now));
                        // Compute targets + apply lerped; track move.
                        let mut max_move = 0.0f32;
                        match key {
                            "eq" => {
                                // No reference: nothing to learn —
                                // status explains, never crash.
                                // With reference: override manual
                                // node gains live (Shawn).
                                if let Some((_, ref_curve, _, _, _)) = &reference {
                                    if analyzed {
                                        let suggestion = suggest_eq(&input_curve, ref_curve);
                                        max_move = apply_eq_override(
                                            setter, &params, &shared,
                                            &suggestion, 0.35);
                                    }
                                }
                            }
                            "mb" => {
                                let thr_p = [&params.mb1_thr, &params.mb2_thr,
                                             &params.mb3_thr, &params.mb4_thr];
                                let rat_p = [&params.mb1_ratio, &params.mb2_ratio,
                                             &params.mb3_ratio, &params.mb4_ratio];
                                let mk_p = [&params.mb1_makeup, &params.mb2_makeup,
                                            &params.mb3_makeup, &params.mb4_makeup];
                                for band in 0..4 {
                                    let (thr, ratio, makeup) = band_target(band);
                                    for (p, t) in [(thr_p[band], thr),
                                                   (rat_p[band], ratio),
                                                   (mk_p[band], makeup)] {
                                        let d = t - p.value();
                                        max_move = max_move.max(d.abs());
                                        if d.abs() > 0.02 {
                                            setter.begin_set_parameter(p);
                                            setter.set_parameter(p, p.value() + d * 0.4);
                                            setter.end_set_parameter(p);
                                        }
                                    }
                                }
                            }
                            _ => { // glue
                                let (gthr, gratio) = match &reference {
                                    Some((_, _, ref_lufs, _, ref_peak))
                                        if integrated > -60.0 => {
                                        let diff = ((true_peak - integrated)
                                            - (ref_peak - ref_lufs)).clamp(-8.0, 8.0);
                                        (((integrated + 3.0) - diff * 0.25).clamp(-40.0, -6.0),
                                         (1.8 + diff * 0.07).clamp(1.2, 2.5))
                                    }
                                    _ => ((integrated + 3.0).clamp(-40.0, -6.0), 1.8),
                                };
                                let makeup = ((integrated + 6.0 - gthr).max(0.0)
                                    * (1.0 - 1.0 / gratio.max(1.0)) * 0.4).clamp(0.0, 2.5);
                                for (p, t) in [(&params.bus_thr, gthr),
                                               (&params.bus_ratio, gratio),
                                               (&params.bus_makeup, makeup)] {
                                    let d = t - p.value();
                                    max_move = max_move.max(d.abs());
                                    if d.abs() > 0.02 {
                                        setter.begin_set_parameter(p);
                                        setter.set_parameter(p, p.value() + d * 0.4);
                                        setter.end_set_parameter(p);
                                    }
                                }
                            }
                        }
                        let stable_id = egui::Id::new(format!("mr_learn_{key}_stable"));
                        let mut stable = ctx.data(|d|
                            d.get_temp::<u8>(stable_id)).unwrap_or(0);
                        if analyzed && max_move < 0.1 {
                            stable = stable.saturating_add(1);
                        } else { stable = 0; }
                        ctx.data_mut(|d| d.insert_temp(stable_id, stable));
                        if analyzed && now - start >= 15.0 && stable >= 3 {
                            ctx.data_mut(|d| {
                                d.insert_temp(on_id, false);
                                d.insert_temp(egui::Id::new(
                                    format!("mr_done_{key}")), true);
                            });
                            diag::log_line(format!(
                                "{} locked after {:.1}s learning (integrated {:.1} LUFS, true peak {:.1} dBTP)",
                                match key {
                                    "eq" => "Auto match",
                                    "mb" => "Multiband auto suggest",
                                    _ => "Glue auto suggest",
                                }, now - start, integrated, true_peak));
                            if let Ok(mut sh) = shared.lock() {
                                sh.status = match key {
                                    "eq" => "Auto match locked — EQ fixed. Press again to re-learn.".into(),
                                    "mb" => "Multiband auto suggest locked — settings fixed.".into(),
                                    _ => "Glue auto suggest locked — settings fixed.".into(),
                                };
                            }
                        }
                    }
                }

                // Auto loudness: slow integral controller with
                // memory (loudness::LoudnessController). Shawn bug
                // x3: gain climbed every press and it "turned
                // itself off" — the old snapshot base cleared on
                // disengage and re-added (target - lagging
                // integrated) each engagement, and the manual-touch
                // detector (0.08 tolerance, no grace) read the
                // host's lagged echo of our own gain set as a
                // manual touch. Controller state now PERSISTS
                // across toggle cycles and preset loads; engaging
                // at target changes nothing; steps are bounded,
                // rate-limited, and require fresh measurement.
                // Learn-then-lock; locked gain survives preset
                // loads. Manual Output-gain grab disengages.
                let loud_id = egui::Id::new("mr_loud_ctl");
                let mut loud_ctl = ctx.data(|d|
                    d.get_temp::<crate::loudness::LoudnessController>(loud_id))
                    .unwrap_or_default();
                // Learn-then-lock (Shawn's design): engage ->
                // learns during playthrough -> locks fixed gain
                // and switches itself OFF. Re-engaging re-learns
                // idempotently (controller memory persists).
                let loud_prev_id = egui::Id::new("mr_loud_prev_on");
                let loud_prev = ctx.data(|d| d.get_temp::<bool>(loud_prev_id))
                    .unwrap_or(false);
                let loud_on_now = params.auto_loudness_on.value();
                if loud_on_now && !loud_prev {
                    diag::log_line(format!(
                        "Auto Loudness learning started (target {:.0} LUFS, integrated {:.1}, recent {:.1})",
                        params.target_lufs.value(), integrated, recent_lufs));
                    ctx.data_mut(|d| d.insert_temp(
                        egui::Id::new("mr_loud_learn_start"), now));
                    loud_ctl.begin_learning();
                }
                ctx.data_mut(|d| d.insert_temp(loud_prev_id, loud_on_now));
                if loud_on_now && !offline {
                    if loud_ctl.manual_touch(now, params.output_gain.value()) {
                        setter.begin_set_parameter(&params.auto_loudness_on);
                        setter.set_parameter(&params.auto_loudness_on, false);
                        setter.end_set_parameter(&params.auto_loudness_on);
                        loud_ctl.learning = false;
                        diag::log_line(format!(
                            "Auto Loudness off: manual output-gain touch after {:.1}s learning",
                            now - ctx.data(|d| d.get_temp::<f64>(
                                egui::Id::new("mr_loud_learn_start")))
                                .unwrap_or(now)));
                        if let Ok(mut s) = shared.lock() {
                            s.status = "Auto loudness off — output gain is manual.".into();
                        }
                    } else {
                        match loud_ctl.tick(now, recent_lufs, short_term,
                            params.target_lufs.value(),
                            params.output_gain.value(),
                            params.soft_clip_target.value()
                                && lim_gr < -1.0,
                            params.clip_drive.value()) {
                            crate::loudness::LoudAction::SetGain(g) => {
                                setter.begin_set_parameter(&params.output_gain);
                                setter.set_parameter(&params.output_gain, g);
                                setter.end_set_parameter(&params.output_gain);
                            }
                            crate::loudness::LoudAction::SetClip(d) => {
                                diag::log_line(format!(
                                    "Auto Loudness soft clip to target: drive {d:.1} dB (limiter GR {lim_gr:.1} dB, recent {recent_lufs:.1} LUFS, target {:.0})",
                                    params.target_lufs.value()));
                                setter.begin_set_parameter(&params.clip_drive);
                                setter.set_parameter(&params.clip_drive, d);
                                setter.end_set_parameter(&params.clip_drive);
                            }
                            crate::loudness::LoudAction::Lock(g) => {
                                diag::log_line(format!(
                                    "Auto Loudness locked: {g:+.1} dB for {:.0} LUFS after {:.1}s learning (integrated {:.1}, recent {:.1}, true peak {:.1} dBTP)",
                                    params.target_lufs.value(),
                                    now - ctx.data(|d| d.get_temp::<f64>(
                                        egui::Id::new("mr_loud_learn_start")))
                                        .unwrap_or(now),
                                    integrated, recent_lufs, true_peak));
                                setter.begin_set_parameter(&params.auto_loudness_on);
                                setter.set_parameter(&params.auto_loudness_on, false);
                                setter.end_set_parameter(&params.auto_loudness_on);
                                if let Ok(mut s) = shared.lock() {
                                    s.status = format!(
                                        "Auto loudness locked: {g:+.1} dB for {:.0} LUFS. Re-engage to re-learn after changes.",
                                        params.target_lufs.value());
                                }
                            }
                            crate::loudness::LoudAction::None => {}
                        }
                    }
                }
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("mr_prog_loud"),
                                  loud_ctl.progress());
                    d.insert_temp(egui::Id::new("mr_done_loud"),
                        loud_ctl.locked_gain.is_some() && !loud_ctl.learning);
                    d.insert_temp(loud_id, loud_ctl);
                });
            }

            // Auto-scale: zoom so the 1380x900 design always fits the
            // REAL window (standalone/DAW/DPI), instead of overflowing.
            // Layout rects are then derived from the actual window size
            // (layout::compute, unit-tested) — no assumed pixels, no
            // scrolling, everything visible.
            let screen = ctx.screen_rect();
            let fit = (screen.width() / layout::DESIGN_W)
                .min(screen.height() / layout::DESIGN_H);
            // Max 2.6 so 4K (3840x2160, fit 2.4) fills the window;
            // 2K (2560x1440, fit 1.6) was already covered.
            let target_zoom = (ctx.zoom_factor() * fit).clamp(0.45, 2.6);
            if (target_zoom - ctx.zoom_factor()).abs() > 0.005 {
                ctx.set_zoom_factor(target_zoom);
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::none())
                .show(ctx, |ui| {
                register_title_font(ctx);
                let full = ui.max_rect();
                let lay = layout::compute(full.width(), full.height());
                let rect = |r: layout::Rect| {
                    egui::Rect::from_min_size(
                        egui::pos2(full.left() + r.x, full.top() + r.y),
                        egui::vec2(r.w, r.h))
                };

                // Reality Shift Mode (Shawn): clever song-title
                // names on/off, top-right toggle, persisted.
                // Normal mode is the fresh-install default; off =
                // plain functional titles.
                let rs_mode = read_rs_mode(ctx);
                set_rs_mode(rs_mode);
                starfield(ui, rs_mode);

                // ---- Header (36) ----
                ui.allocate_ui_at_rect(rect(lay.header), |ui| {
                    ui.horizontal_centered(|ui| {
                        // Small orbit mark — quiet space nod.
                        let (orbit, _) = ui.allocate_exact_size(
                            egui::vec2(34.0, 24.0), egui::Sense::hover());
                        if rs_mode {
                            let painter = ui.painter();
                            let c = orbit.center();
                            painter.circle_filled(c, 5.0, accent());
                            for i in 0..28 {
                                let a = std::f32::consts::TAU * i as f32 / 28.0;
                                let pt = c + egui::vec2(a.cos() * 15.0, a.sin() * 6.0);
                                painter.circle_filled(pt, 1.0, MUTED.gamma_multiply(0.8));
                            }
                            painter.circle_filled(c + egui::vec2(15.0, 0.0), 2.0, STAR);
                        }
                        ui.label(egui::RichText::new("MASTERING REALITY")
                            .font(title_font_id_themed(ctx, rs_mode))
                            .color(STAR));
                        ui.label(egui::RichText::new(format!("v{VERSION}"))
                            .color(steel()).size(12.0));
                        let advisor_id = egui::Id::new("mr_advisor_open");
                        let mut advisor_open = ctx.data(|d| d.get_temp::<bool>(advisor_id)).unwrap_or(false);
                        if engaged_button(ui, if advisor_open { "Advisor" } else { "Advisor" }, advisor_open).clicked() {
                            advisor_open = !advisor_open;
                            diag::log_line(format!(
                                "action result: Advisor overlay {}",
                                if advisor_open { "opened" } else { "closed" }));
                            ctx.data_mut(|d| {
                                d.insert_temp(advisor_id, advisor_open);
                                if advisor_open {
                                    // One overlay at a time.
                                    d.insert_temp(egui::Id::new("mr_manual_open"), false);
                                    // Refocus question field on open.
                                    d.insert_temp(egui::Id::new(
                                        "mr_advisor_focus_done"), false);
                                }
                            });
                        }
                        let manual_id = egui::Id::new("mr_manual_open");
                        let mut manual_open = ctx.data(|d| d.get_temp::<bool>(manual_id)).unwrap_or(false);
                        if engaged_button(ui, "Manual", manual_open).clicked() {
                            manual_open = !manual_open;
                            diag::log_line(format!(
                                "action result: Manual overlay {}",
                                if manual_open { "opened" } else { "closed" }));
                            ctx.data_mut(|d| {
                                d.insert_temp(manual_id, manual_open);
                                if manual_open {
                                    d.insert_temp(egui::Id::new("mr_advisor_open"), false);
                                }
                            });
                        }
                        {
                            let undo_id = egui::Id::new("mr_undo_stack");
                            let stack = ctx.data(|d| d.get_temp::<
                                Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                .unwrap_or_default();
                            if ui.add_enabled(!stack.is_empty(),
                                egui::Button::new(format!("Undo ({})", stack.len())))
                                .clicked() {
                                diag::log_line(format!(
                                    "button hit: Undo ({} step(s) available)",
                                    stack.len()));
                                let mut stack = stack;
                                if let Some((snap, eq, gain, nodes)) = stack.pop() {
                                    comp_restore(setter, &params, &snap);
                                    // Restore manual EQ node gains
                                    // (learning overrides them live;
                                    // Undo brings his settings back).
                                    for (p, v) in eq_gain_params(&params)
                                        .iter().zip(&nodes) {
                                        setter.begin_set_parameter(*p);
                                        setter.set_parameter(*p, *v);
                                        setter.end_set_parameter(*p);
                                    }
                                    setter.begin_set_parameter(&params.output_gain);
                                    setter.set_parameter(&params.output_gain, gain);
                                    setter.end_set_parameter(&params.output_gain);
                                    if let Ok(mut sh) = shared.lock() {
                                        sh.auto_eq = eq;
                                        sh.status = "Undone.".into();
                                        diag::log_line(
                                            "action result: Undo ok".into());
                                    }
                                }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                        }
                        // Preset browser: prev/next + grouped selector
                        // + save/delete user presets.
                        ui.separator();
                        let presets_id = egui::Id::new("mr_presets");
                        let current_id = egui::Id::new("mr_preset_current");
                        let mut all_presets = ctx.data(|d| d.get_temp::<Vec<crate::presets::Preset>>(presets_id))
                            .unwrap_or_else(|| {
                                let mut v = crate::presets::factory_presets();
                                v.extend(crate::presets::list_user_presets());
                                v
                            });
                        let mut current = ctx.data(|d| d.get_temp::<String>(current_id))
                            .unwrap_or_else(|| "Default / Flat".to_string());
                        let idx = all_presets.iter().position(|p| p.name == current).unwrap_or(0);
                        if engaged_button(ui, "<",
                                flash_active(ctx, "mr_preset_prev_flash", 0.8)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_prev_flash");
                            let next = (idx + all_presets.len() - 1) % all_presets.len();
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &all_presets[next].clone());
                            // Preset load is not a manual touch:
                            // Interstellar Auto re-dials from the preset,
                            // loudness controller adopts the gain.
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_auto_tracked"),
                                              Vec::<f32>::new());
                                d.insert_temp(egui::Id::new("mr_auto_prev"), false);
                                d.insert_temp(egui::Id::new("mr_auto_manual_hits"), 0u8);
                            });
                            if let Some(mut ctl) = ctx.data(|d| d.get_temp::<
                                crate::loudness::LoudnessController>(
                                egui::Id::new("mr_loud_ctl"))) {
                                // Locked loudness gain is not
                                // clobbered by preset loads.
                                if let Some(locked) = ctl.locked_gain {
                                    if !params.auto_loudness_on.value() {
                                        setter.begin_set_parameter(&params.output_gain);
                                        setter.set_parameter(&params.output_gain, locked);
                                        setter.end_set_parameter(&params.output_gain);
                                    }
                                }
                                ctl.adopt(params.output_gain.value());
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_loud_ctl"), ctl));
                            }
                            current = all_presets[next].name.clone();
                        }
                        egui::ComboBox::from_id_salt("mr_preset_combo")
                            .width(178.0)
                            .selected_text(format!("{} — {}", all_presets[idx].genre, current))
                            .show_ui(ui, |ui| {
                                let mut last_genre = String::new();
                                for preset in all_presets.clone() {
                                    if preset.genre != last_genre {
                                        ui.label(egui::RichText::new(preset.genre.to_uppercase())
                                            .color(accent()).strong().size(10.0));
                                        last_genre = preset.genre.clone();
                                    }
                                    if ui.selectable_label(preset.name == current,
                                            &preset.name).clicked() {
                                        {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &preset);
                            // Preset load is not a manual touch:
                            // Interstellar Auto re-dials from the preset,
                            // loudness controller adopts the gain.
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_auto_tracked"),
                                              Vec::<f32>::new());
                                d.insert_temp(egui::Id::new("mr_auto_prev"), false);
                                d.insert_temp(egui::Id::new("mr_auto_manual_hits"), 0u8);
                            });
                            if let Some(mut ctl) = ctx.data(|d| d.get_temp::<
                                crate::loudness::LoudnessController>(
                                egui::Id::new("mr_loud_ctl"))) {
                                // Locked loudness gain is not
                                // clobbered by preset loads.
                                if let Some(locked) = ctl.locked_gain {
                                    if !params.auto_loudness_on.value() {
                                        setter.begin_set_parameter(&params.output_gain);
                                        setter.set_parameter(&params.output_gain, locked);
                                        setter.end_set_parameter(&params.output_gain);
                                    }
                                }
                                ctl.adopt(params.output_gain.value());
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_loud_ctl"), ctl));
                            }
                                        current = preset.name.clone();
                                    }
                                }
                            });
                        if engaged_button(ui, ">",
                                flash_active(ctx, "mr_preset_next_flash", 0.8)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_next_flash");
                            let next = (idx + 1) % all_presets.len();
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &all_presets[next].clone());
                            // Preset load is not a manual touch:
                            // Interstellar Auto re-dials from the preset,
                            // loudness controller adopts the gain.
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_auto_tracked"),
                                              Vec::<f32>::new());
                                d.insert_temp(egui::Id::new("mr_auto_prev"), false);
                                d.insert_temp(egui::Id::new("mr_auto_manual_hits"), 0u8);
                            });
                            if let Some(mut ctl) = ctx.data(|d| d.get_temp::<
                                crate::loudness::LoudnessController>(
                                egui::Id::new("mr_loud_ctl"))) {
                                // Locked loudness gain is not
                                // clobbered by preset loads.
                                if let Some(locked) = ctl.locked_gain {
                                    if !params.auto_loudness_on.value() {
                                        setter.begin_set_parameter(&params.output_gain);
                                        setter.set_parameter(&params.output_gain, locked);
                                        setter.end_set_parameter(&params.output_gain);
                                    }
                                }
                                ctl.adopt(params.output_gain.value());
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_loud_ctl"), ctl));
                            }
                            current = all_presets[next].name.clone();
                        }
                        if engaged_button(ui, "Save preset…",
                                flash_active(ctx, "mr_preset_save_flash", 2.0)
                                || ctx.data(|d| d.get_temp::<bool>(
                                    egui::Id::new("mr_preset_save_open"))).unwrap_or(false)).clicked() {
                            ctx.data_mut(|d| {
                                diag::log_line(
                                    "action result: Save preset dialog opened".into());
                                d.insert_temp(
                                    egui::Id::new("mr_preset_save_open"), true);
                                d.insert_temp(
                                    egui::Id::new("mr_preset_focus_done"), false);
                            });
                        }
                        let is_user = all_presets[idx].factory == false;
                        if ui.add_enabled(is_user,
                                egui::Button::new("Delete")).clicked() {
                            diag::log_line(
                                "button hit: Delete preset".into());
                            match crate::presets::delete_user_preset(&current) {
                                Ok(()) => {
                                    diag::log_line(format!(
                                        "preset deleted: '{current}'"));
                                    if let Ok(mut s) = shared.lock() {
                                        s.status = format!("Deleted preset '{current}'.");
                                    }
                                    all_presets.retain(|p| p.name != current);
                                    current = "Default / Flat".to_string();
                                }
                                Err(e) => {
                                    diag::error(format!(
                                        "preset delete failed ('{current}'): {e}"));
                                    if let Ok(mut s) = shared.lock() {
                                        s.status = format!("Delete failed: {e}");
                                    }
                                }
                            }
                        }
                        // Restore preset defaults (Shawn): reset
                        // every parameter to the selected preset's
                        // saved values, undoing Interstellar Auto/manual changes.
                        // Absolute and idempotent; Interstellar Auto/auto-
                        // loudness switches keep their state.
                        if engaged_button(ui, "Restore preset",
                                flash_active(ctx, "mr_preset_restore_flash", 1.5)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_restore_flash");
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &all_presets[idx].clone());
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_auto_tracked"),
                                              Vec::<f32>::new());
                                d.insert_temp(egui::Id::new("mr_auto_prev"), false);
                                d.insert_temp(egui::Id::new("mr_auto_manual_hits"), 0u8);
                            });
                            diag::log_line(format!(
                                "preset restored to saved values: '{current}'"));
                            if let Ok(mut sh) = shared.lock() {
                                sh.status = format!("Restored preset defaults: {current}.");
                            }
                        }
                        ctx.data_mut(|d| {
                            d.insert_temp(presets_id, all_presets);
                            d.insert_temp(current_id, current);
                        });
                        // Reality Shift Mode toggle — top right.
                        ui.with_layout(egui::Layout::right_to_left(
                            egui::Align::Center), |ui| {
                            if engaged_button(ui,
                                if rs_mode { "Reality Shift Mode" }
                                else { "Reality Shift Mode" },
                                rs_mode).clicked() {
                                let on = !rs_mode;
                                diag::log_line(format!("mode: {}",
                                    if on { "Reality Shift Mode" }
                                    else { "Normal mode" }));
                                ctx.data_mut(|d| d.insert_temp(egui::Id::new("mr_reality_shift_mode"), on));
                                let dir = crate::presets::user_preset_dir();
                                if let Some(parent) = dir.parent() {
                                    let _ = std::fs::create_dir_all(parent);
                                    let _ = std::fs::write(
                                        parent.join("reality-shift-mode.txt"),
                                        if on { "on" } else { "off" });
                                }
                            }
                        });
                    });
                });

                if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("mr_preset_save_open"))).unwrap_or(false) {
                    let name_id = egui::Id::new("mr_preset_save_name");
                    let mut name = ctx.data(|d| d.get_temp::<String>(name_id)).unwrap_or_default();
                    egui::Window::new("Save preset")
                        .collapsible(false).resizable(false)
                        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                        .show(ctx, |ui| {
                            ui.label("Preset name:");
                            let name_resp = ui.add(
                                egui::TextEdit::singleline(&mut name)
                                    .id_salt("mr_preset_name_field"));
                            // Focus the field when the dialog opens
                            // so typing works immediately.
                            let focus_id = egui::Id::new("mr_preset_focus_done");
                            if !ctx.data(|d| d.get_temp::<bool>(focus_id))
                                .unwrap_or(false) {
                                name_resp.request_focus();
                                ctx.data_mut(|d| d.insert_temp(focus_id, true));
                            }
                            ui.horizontal(|ui| {
                                if engaged_button(ui, "Save",
                                        flash_active(ctx, "mr_preset_save_flash", 2.0)).clicked()
                                        && !name.trim().is_empty() {
                                    mark_flash(ctx, "mr_preset_save_flash");
                                    let preset = capture_preset(&params, name.trim());
                                    let msg = match crate::presets::save_user_preset(&preset) {
                                        Ok(_) => { diag::log_line(format!(
                                                "preset saved: '{}'", preset.name));
                                            format!("Saved preset '{}' to Mastering Reality/Presets (Documents on Windows, ~/Library/Application Support on Mac).", preset.name) }
                                        Err(e) => { diag::error(format!(
                                                "preset save failed ('{}'): {e}", preset.name));
                                            format!("Save failed: {e}") }
                                    };
                                    if let Ok(mut s) = shared.lock() { s.status = msg; }
                                    // Refresh list + select the new preset.
                                    let mut v = crate::presets::factory_presets();
                                    v.extend(crate::presets::list_user_presets());
                                    ctx.data_mut(|d| {
                                        d.insert_temp(egui::Id::new("mr_presets"), v);
                                        d.insert_temp(egui::Id::new("mr_preset_current"), preset.name.clone());
                                        d.insert_temp(egui::Id::new("mr_preset_save_open"), false);
                                    });
                                }
                                if engaged_button(ui, "Cancel", false).clicked() {
                                    diag::log_line(
                                        "action result: Save preset cancelled".into());
                                    ctx.data_mut(|d| d.insert_temp(
                                        egui::Id::new("mr_preset_save_open"), false));
                                }
                            });
                        });
                    ctx.data_mut(|d| d.insert_temp(name_id, name));
                }

                if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("mr_advisor_open"))).unwrap_or(false) {
                    // Optional Ollama advisor overlay. Contacts Ollama
                    // ONLY when Ask is pressed; zero impact otherwise.
                    section_at(ui, rect(lay.manual),
                        "Advisor — local Ollama (optional)", |ui| {
                        // Installed-model auto-detect (Shawn: the
                        // persisted old default llama3.1 404'd —
                        // it was never installed). On first open,
                        // ask Ollama /api/tags what's installed;
                        // pick from that list, migrating stale
                        // saved names to an installed model.
                        let (installed_models, models_state) = {
                            let sh = shared.lock().unwrap();
                            (sh.advisor_models.clone(), sh.advisor_models_state)
                        };
                        if models_state == 0 {
                            if let Ok(mut sh) = shared.lock() {
                                sh.advisor_models_state = 1;
                            }
                            let shared_tags = shared.clone();
                            std::thread::spawn(move || {
                                let t0 = std::time::Instant::now();
                                let models = ureq::get(
                                        "http://127.0.0.1:11434/api/tags")
                                    .timeout(std::time::Duration::from_secs(3))
                                    .call().ok()
                                    .and_then(|r| r.into_json::<serde_json::Value>().ok())
                                    .and_then(|v| v.get("models")
                                        .and_then(|m| m.as_array()).cloned())
                                    .map(|arr| arr.iter()
                                        .filter_map(|m| m.get("name")
                                            .and_then(|n| n.as_str())
                                            .map(|s| s.to_string()))
                                        .collect::<Vec<String>>())
                                    .unwrap_or_default();
                                diag::log_line(format!(
                                    "advisor model list: {} installed model(s) in {}ms{}",
                                    models.len(), t0.elapsed().as_millis(),
                                    if models.is_empty() {
                                        " (Ollama not reachable or none installed)"
                                    } else { "" }));
                                if let Ok(mut sh) = shared_tags.lock() {
                                    sh.advisor_models = models;
                                    sh.advisor_models_state = 2;
                                }
                            });
                        }
                        let model_id = egui::Id::new("mr_advisor_model");
                        let saved_model = ctx.data(|d| d.get_temp::<String>(model_id))
                            .unwrap_or_else(|| {
                                std::fs::read_to_string(crate::presets::user_preset_dir()
                                    .parent().unwrap().join("advisor-model.txt"))
                                    .map(|t| t.trim().to_string())
                                    .unwrap_or_else(|_| "qwen2.5:3b".to_string())
                            });
                        let mut model = pick_advisor_model(
                            &saved_model, &installed_models);
                        if model != saved_model && !installed_models.is_empty() {
                            // Persist the migration so the stale
                            // name never comes back.
                            let dir = crate::presets::user_preset_dir();
                            if let Some(parent) = dir.parent() {
                                let _ = std::fs::create_dir_all(parent);
                                let _ = std::fs::write(
                                    parent.join("advisor-model.txt"), &model);
                            }
                        }
                        let q_id = egui::Id::new("mr_advisor_question");
                        let mut question = ctx.data(|d| d.get_temp::<String>(q_id)).unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Model:").color(MUTED).size(11.0));
                            if installed_models.is_empty() {
                                ui.add_sized([220.0, 22.0],
                                    egui::TextEdit::singleline(&mut model)
                                        .id_salt("mr_advisor_model_field"));
                            } else {
                                egui::ComboBox::from_id_salt("mr_advisor_model_picker")
                                    .selected_text(model.clone())
                                    .width(220.0)
                                    .show_ui(ui, |ui| {
                                        for m in &installed_models {
                                            ui.selectable_value(
                                                &mut model, m.clone(), m);
                                        }
                                    });
                            }
                            ui.label(egui::RichText::new(
                                "Local Ollama at 127.0.0.1:11434. Advisor proposes; nothing changes until you press Apply.")
                                .color(MUTED).size(11.0));
                        });
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Your question (or leave blank for a general read):")
                            .color(MUTED).size(11.0));
                        let q_resp = ui.add_sized([900.0, 60.0],
                            egui::TextEdit::multiline(&mut question)
                                .id_salt("mr_advisor_question_field")
                                .hint_text(
                                "e.g. Why does the low end feel boomy? What should I tweak first?"));
                        // Focus the question field when the advisor
                        // opens so typing works immediately (with
                        // the egui-baseview Windows keyboard-focus
                        // workaround enabled in Cargo.toml).
                        let focus_id = egui::Id::new("mr_advisor_focus_done");
                        if !ctx.data(|d| d.get_temp::<bool>(focus_id))
                            .unwrap_or(false) {
                            q_resp.request_focus();
                            ctx.data_mut(|d| d.insert_temp(focus_id, true));
                        }
                        ui.add_space(6.0);
                        let (busy, answer) = {
                            let sh = shared.lock().unwrap();
                            (sh.advisor_busy, sh.advisor_answer.clone())
                        };
                        if ui.add_enabled(!busy, egui::Button::new(
                                egui::RichText::new(
                                    if busy { "Asking…" } else { "Ask advisor" })
                                    .color(if busy {
                                        egui::Color32::from_rgb(8, 16, 28)
                                    } else { STAR }).strong())
                                .fill(if busy { accent() }
                                      else { egui::Color32::from_rgb(34, 42, 56) })
                                .rounding(8.0)).clicked() {
                            // Persist model choice.
                            let dir = crate::presets::user_preset_dir();
                            if let Some(parent) = dir.parent() {
                                let _ = std::fs::create_dir_all(parent);
                                let _ = std::fs::write(parent.join("advisor-model.txt"), &model);
                            }
                            let preset_name = ctx.data(|d| d.get_temp::<String>(
                                egui::Id::new("mr_preset_current")))
                                .unwrap_or_else(|| "Default / Flat".into());
                            let settings: Vec<String> = float_params(&params).iter()
                                .map(|(id, p)| format!("{id}={:.2}", p.value())).collect();
                            let curve_diff: Vec<String> = match &reference {
                                Some((_, rc, _, _, _)) => (0..EQ_BANDS)
                                    .map(|i| format!("{:.0}Hz:{:+.1}dB", EQ_FREQS[i], input_curve[i] - rc[i]))
                                    .collect(),
                                None => vec!["no reference loaded".into()],
                            };
                            let prompt = format!(
                                "You are a mastering advisor inside the Mastering Reality plugin.                                  Explain in plain language and suggest concrete tweaks. Do not claim you changed anything. After your explanation, end with a machine-readable block exactly like:\n```settings\neq3=1.5\nbus_thr=-14\n```\nOnly include settings you recommend changing, using these ids: hpf_freq, lowpass_freq, eq_amount, eq1-eq8 (band gains dB), mb1_thr..mb4_thr, mb1_ratio..mb4_ratio, mb1_makeup..mb4_makeup, bus_thr, bus_ratio, bus_attack, bus_release, bus_makeup, clip_drive, ceiling, target_lufs, output_gain, input_trim. Values are absolute settings, not deltas. If no changes, emit an empty settings block.\n                                 Preset: {preset_name}. Reference: {}.\n                                 Integrated {integrated:.1} LUFS (target {:.1}), true peak {true_peak:.1} dBTP,                                  limiter GR {lim_gr:.1} dB, glue GR {bus_gr:.1} dB, multiband GR {:?}.\n                                 Curve difference vs reference per band: {}.\n                                 Current settings: {}.\nQuestion: {}",
                                reference.as_ref().map(|(n, _, _, _, _)| n.as_str()).unwrap_or("none"),
                                params.target_lufs.value(), mb_gr,
                                curve_diff.join(", "), settings.join(", "),
                                if question.trim().is_empty() { "Give a general read of this master and the top tweaks." } else { question.trim() });
                            if let Ok(mut sh) = shared.lock() {
                                sh.advisor_busy = true;
                                sh.advisor_answer = "Asking local Ollama…".into();
                            }
                            diag::log_line(format!(
                                "advisor request started (model '{model}')"));
                            let shared2 = shared.clone();
                            let model2 = model.clone();
                            std::thread::spawn(move || {
                                let t0 = std::time::Instant::now();
                                // Match File Namer AI's working setup:
                                // 127.0.0.1 (localhost can resolve to
                                // IPv6 ::1, which Ollama may not
                                // listen on), /api/chat, qwen2.5:3b
                                // default. Surface the real error.
                                let answer = match ureq::post("http://127.0.0.1:11434/api/chat")
                                    .timeout(std::time::Duration::from_secs(180))
                                    .send_json(serde_json::json!({
                                        "model": model2, "stream": false,
                                        "messages": [{ "role": "user",
                                                       "content": prompt }] }))
                                {
                                    Ok(resp) => {
                                        let text = resp.into_json::<serde_json::Value>()
                                            .ok()
                                            .and_then(|v| v.get("message")
                                                .and_then(|m| m.get("content"))
                                                .and_then(|r| r.as_str()).map(|t| t.to_string()));
                                        match text {
                                            Some(t) => {
                                                diag::log_line(format!(
                                                    "advisor request succeeded (model '{model2}', {} chars, {}ms)",
                                                    t.chars().count(),
                                                    t0.elapsed().as_millis()));
                                                t
                                            }
                                            None => {
                                                diag::error(format!(
                                                    "advisor request failed (model '{model2}', {}ms): Ollama replied without text",
                                                    t0.elapsed().as_millis()));
                                                "Ollama replied without text.".into()
                                            }
                                        }
                                    }
                                    Err(ureq::Error::Status(code, resp)) => {
                                        diag::error(format!(
                                            "advisor request failed (model '{model2}', {}ms): Ollama HTTP {code}",
                                            t0.elapsed().as_millis()));
                                        let body = resp.into_string().unwrap_or_default();
                                        format!("Ollama error {code}: {} (model '{model2}' — check it is installed, e.g. ollama list). Advisor is optional, everything else works.",
                                            body.trim().chars().take(200).collect::<String>())
                                    }
                                    Err(e) => {
                                        diag::error(format!(
                                            "advisor request failed (model '{model2}', {}ms): Ollama not reachable ({e})",
                                            t0.elapsed().as_millis()));
                                        format!(
                                        "Ollama not reachable at 127.0.0.1:11434 ({e}) — advisor is optional, everything else works.")
                                    }
                                };
                                if let Ok(mut sh) = shared2.lock() {
                                    sh.advisor_answer = answer;
                                    sh.advisor_busy = false;
                                }
                            });
                        }
                        ui.add_space(8.0);
                        // Advisor Apply: proposed changes list,
                        // guardrail-clamped, never auto-applied.
                        // Answer + proposals scroll together in the
                        // space left; Apply/Discard are pinned below
                        // the scroll area so they are always
                        // reachable (Shawn: long answers pushed
                        // Apply below the panel fold).
                        let proposals = parse_advisor_settings(&answer);
                        let dismissed = ctx.data(|d| d.get_temp::<String>(
                            egui::Id::new("mr_advisor_dismissed")))
                            .unwrap_or_default();
                        let show_proposals = !proposals.is_empty()
                            && dismissed != answer;
                        let visible = if show_proposals {
                            advisor_visible_proposals(&proposals, |id| {
                                float_params(&params).iter()
                                    .find(|(i, _)| *i == id)
                                    .map(|(_, p)| p.value())
                            })
                        } else { Vec::new() };
                        let display = advisor_display_text(&answer);
                        // Reserve the pinned button row.
                        let footer = if show_proposals { 44.0 } else { 0.0 };
                        let scroll_h = (ui.available_height() - footer)
                            .max(80.0);
                        egui::ScrollArea::vertical()
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                            ui.label(egui::RichText::new(
                                if display.is_empty() {
                                    "Ask a question and the advisor will read the measurements and suggest tweaks."
                                } else { &display })
                                .color(STAR).size(13.0));
                            if show_proposals {
                                ui.add_space(8.0);
                                if visible.is_empty() {
                                    ui.label(egui::RichText::new(
                                        "The advisor's suggestions match your current settings — nothing to change.")
                                        .color(accent_light()).strong()
                                        .size(12.0));
                                } else {
                                    ui.label(egui::RichText::new(
                                        "Proposed changes (nothing applied yet):")
                                        .color(accent_light()).strong()
                                        .size(12.0));
                                    for (id, v, cur) in &visible {
                                        ui.label(egui::RichText::new(
                                            match cur {
                                                Some(c) => format!(
                                                    "{}: {} -> {}",
                                                    advisor_plain_name(
                                                        id, rs_mode),
                                                    advisor_format_value(
                                                        id, *c),
                                                    advisor_format_value(
                                                        id, *v)),
                                                None => format!(
                                                    "{}: -> {}",
                                                    advisor_plain_name(
                                                        id, rs_mode),
                                                    advisor_format_value(
                                                        id, *v)),
                                            })
                                            .color(STAR).size(12.0));
                                    }
                                }
                            }
                        });
                        if show_proposals {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if engaged_button(ui,
                                    "Apply advisor suggestions", false).clicked() {
                                    // Undo snapshot first.
                                    let undo_id = egui::Id::new("mr_undo_stack");
                                    let mut stack = ctx.data(|d| d.get_temp::<
                                        Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                        .unwrap_or_default();
                                    stack.push((comp_snapshot(&params), auto_eq,
                                                params.output_gain.value(),
                                                params.eq_gains()));
                                    if stack.len() > 20 { stack.remove(0); }
                                    ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                                    let fps = float_params(&params);
                                    for (id, v, _) in &visible {
                                        if let Some((_, par)) = fps.iter()
                                            .find(|(i, _)| i == id) {
                                            setter.begin_set_parameter(*par);
                                            setter.set_parameter(*par, *v);
                                            setter.end_set_parameter(*par);
                                        }
                                    }
                                    diag::log_line(format!(
                                        "advisor suggestions applied: {} change(s)",
                                        visible.len()));
                                    if let Ok(mut sh) = shared.lock() {
                                        sh.status = format!(
                                            "Applied {} advisor suggestion(s). Undo restores previous settings.",
                                            visible.len());
                                    }
                                    let ans = answer.clone();
                                    ctx.data_mut(|d| d.insert_temp(
                                        egui::Id::new("mr_advisor_dismissed"), ans));
                                }
                                if engaged_button(ui, "Discard", false).clicked() {
                                    diag::log_line(
                                        "advisor suggestions discarded".into());
                                    let ans = answer.clone();
                                    ctx.data_mut(|d| d.insert_temp(
                                        egui::Id::new("mr_advisor_dismissed"), ans));
                                }
                            });
                        }
                        ctx.data_mut(|d| {
                            d.insert_temp(model_id, model);
                            d.insert_temp(q_id, question);
                        });
                    });
                    // Static panel: repaint at the idle cadence
                    // unless a request/model-list load is in
                    // flight (typing repaints on input events).
                    // This was a flat 33 ms — 30 fps forever
                    // while the advisor sat open.
                    let advisor_busy = shared.lock()
                        .map(|sh| sh.advisor_busy
                            || sh.advisor_models_state == 1)
                        .unwrap_or(false);
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(
                            repaint_ms(false,
                                advisor_busy || update_busy,
                                false)));
                    return;
                }

                if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("mr_manual_open"))).unwrap_or(false) {
                    // Manual replaces the main area (no scrolling).
                    section_at(ui, rect(lay.manual),
                        "Manual — how to use Mastering Reality", |ui| {
                        // Diagnostics logging controls (standalone
                        // and VST3): toggle + copy, no main-UI
                        // scrolling added. On by default.
                        ui.horizontal(|ui| {
                            let on = diag::enabled();
                            if engaged_button(ui,
                                if on { "Diagnostics logging: ON" }
                                else { "Diagnostics logging: OFF" },
                                on).clicked() {
                                diag::set_enabled(!on);
                            }
                            if engaged_button(ui, "Copy log", false).clicked() {
                                // Newest ~24k chars, whole lines,
                                // sanitized, with a header: paste
                                // targets truncate long pastes
                                // from the end, so the whole log
                                // lost its newest lines.
                                let copied = diag::copy_log();
                                let chars = copied.text.chars().count();
                                ctx.copy_text(copied.text);
                                // egui's clipboard is write-only,
                                // so there is no readback to
                                // verify against; log that plainly.
                                diag::log_line(format!(
                                    "log copied to clipboard (newest {} of {} lines, {chars} chars; clipboard readback not available)",
                                    copied.lines, copied.total_lines));
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_diag_msg"),
                                    format!("Copied newest {} of {} log lines.",
                                            copied.lines, copied.total_lines)));
                            }
                            if engaged_button(ui, "Export log to Downloads", false).clicked() {
                                // Timestamped, sanitized copy in
                                // the Downloads known folder,
                                // ready to upload.
                                let msg = match diag::export_to_downloads(
                                    VERSION, "manual export") {
                                    Ok(name) => format!(
                                        "Saved {name} in Downloads — upload that file."),
                                    Err(e) => e,
                                };
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_diag_msg"), msg));
                            }
                            if engaged_button(ui, "Send log", false).clicked() {
                                // Opens a prefilled GitHub issue
                                // in the browser; nothing is sent
                                // until the user reviews/submits.
                                let msg = match diag::send_log(VERSION) {
                                    Ok(()) => "Opened a prefilled GitHub issue — review the log there, then submit.".to_string(),
                                    Err(e) => e,
                                };
                                diag::log_line(
                                    "send log: opened prefilled GitHub issue".into());
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_diag_msg"), msg));
                            }
                            let msg = ctx.data(|d| d.get_temp::<String>(
                                egui::Id::new("mr_diag_msg")))
                                .unwrap_or_default();
                            ui.label(egui::RichText::new(
                                if msg.is_empty() {
                                    "Mastering Reality/mastering-reality.log (Documents on Windows, ~/Library/Application Support on Mac) (rotates at 1 MB, no audio recorded)".to_string()
                                } else { msg })
                                .color(MUTED).size(11.0));
                        });
                        ui.add_space(6.0);
                        ui.columns(2, |cols| {
                            for (i, (head, body)) in MANUAL.iter().enumerate() {
                                let ui = &mut cols[i % 2];
                                ui.label(egui::RichText::new(*head)
                                    .color(accent_light()).strong().size(12.5));
                                ui.label(egui::RichText::new(manual_text(body, rs_mode))
                                    .color(STAR).size(11.5));
                                ui.add_space(7.0);
                            }
                        });
                    });
                    // Static text: idle cadence, not 30 fps
                    // while the manual sits open.
                    ctx.request_repaint_after(
                        std::time::Duration::from_millis(
                            repaint_ms(false, update_busy, false)));
                    return;
                }

                // ---- Meter bridge (158) ----
                section_at(ui, rect(lay.bridge),
                    if rs_mode { "Shattering Limiter" } else { "Limiter" }, |ui| {
                    ui.horizontal_top(|ui| {
                        cell(ui, 128.0, 118.0, |ui| {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(
                                if integrated <= -70.0 { "—".to_string() }
                                else { format!("{integrated:.1}") })
                                .color(STAR).strong().size(36.0).monospace());
                            ui.label(egui::RichText::new("LUFS INTEGRATED")
                                .color(MUTED).size(10.0));
                            ui.label(egui::RichText::new(
                                if true_peak <= -69.0 { "True peak -- dBTP".to_string() }
                                else { format!("True peak {true_peak:.1} dBTP") })
                                .color(if true_peak > -1.0 { PINK } else { steel() })
                                .size(11.0).monospace());
                        });
                        ui.separator();
                        // Live input traffic light (Shawn): red too
                        // hot, amber too quiet, green just right.
                        cell(ui, 100.0, 118.0, |ui| {
                            use crate::analysis::{classify_input, InputLevel};
                            let lvl_id = egui::Id::new("mr_input_level");
                            let prev = ctx.data(|d| d.get_temp::<u8>(lvl_id))
                                .unwrap_or(0);
                            let prev = match prev { 1 => InputLevel::TooQuiet,
                                2 => InputLevel::JustRight,
                                3 => InputLevel::TooHot,
                                _ => InputLevel::NoSignal };
                            let lvl = classify_input(prev,
                                live_input_peak_db, live_input_rms_db);
                            ctx.data_mut(|d| d.insert_temp(lvl_id,
                                match lvl { InputLevel::NoSignal => 0u8,
                                    InputLevel::TooQuiet => 1,
                                    InputLevel::JustRight => 2,
                                    InputLevel::TooHot => 3 }));
                            let (color, text) = match lvl {
                                InputLevel::TooHot => (PINK, "TOO HOT"),
                                InputLevel::TooQuiet => (AMBER, "TOO QUIET"),
                                InputLevel::JustRight => (GREEN, "JUST RIGHT"),
                                InputLevel::NoSignal => (MUTED, "NO SIGNAL"),
                            };
                            ui.label(egui::RichText::new("INPUT LEVEL")
                                .color(MUTED).size(10.0).strong());
                            let (dot, _) = ui.allocate_exact_size(
                                egui::vec2(30.0, 30.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 13.0, color);
                            ui.painter().circle_stroke(dot.center(), 13.0,
                                egui::Stroke::new(1.5, color.gamma_multiply(0.5)));
                            ui.label(egui::RichText::new(text)
                                .color(color).size(13.0).strong());
                            ui.label(egui::RichText::new(
                                if live_input_peak_db <= -69.0 {
                                    "peak -- dB".to_string()
                                } else {
                                    format!("peak {:+.1} dB", live_input_peak_db)
                                }).color(STAR).size(10.5).monospace());
                            if lvl == InputLevel::TooHot
                                && engaged_button(ui, "Trim to -6 dB", false)
                                    .clicked() {
                                setter.begin_set_parameter(&params.input_trim);
                                setter.set_parameter(&params.input_trim,
                                    (-6.0 - input_peak_db).clamp(-24.0, 12.0));
                                setter.end_set_parameter(&params.input_trim);
                                diag::log_line(format!(
                                    "action result: Trim to -6 dB ok (input trim {:.1} dB)",
                                    params.input_trim.value()));
                            }
                        });
                        ui.separator();
                        ui.vertical(|ui| {
                            meter(ui, "Integrated", integrated, -40.0, -6.0,
                                  if integrated <= -69.0 { "-- LUFS".into() } else { format!("{integrated:.1} LUFS") }, 132.0);
                            meter(ui, "Short-term", short_term, -40.0, -6.0,
                                  if short_term <= -69.0 { "-- LUFS".into() } else { format!("{short_term:.1} LUFS") }, 132.0);
                            meter(ui, "Momentary", momentary, -40.0, -6.0,
                                  if momentary <= -69.0 { "-- LUFS".into() } else { format!("{momentary:.1} LUFS") }, 132.0);
                            meter(ui, "True peak", true_peak, -12.0, 0.0,
                                  if true_peak <= -69.0 { "-- dBTP".into() } else { format!("{true_peak:.1} dBTP") }, 132.0);
                            ui.horizontal(|ui| {
                                ui.add_sized([74.0, 14.0], egui::Label::new(
                                    egui::RichText::new("Limiter GR").color(MUTED).size(10.5)));
                                gr_meter(ui, lim_gr, 132.0);
                                ui.label(egui::RichText::new(format!("{lim_gr:.1} dB"))
                                    .color(STAR).size(10.5).monospace());
                            });
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            knob_detents(ui, setter, &params.target_lufs, "Target", 50.0, &[-19.0, -16.0, -15.0, -14.0, -11.0, -9.0]);
                            knob(ui, setter, &params.output_gain, "Output gain", 50.0);
                            knob(ui, setter, &params.ceiling, "Ceiling", 50.0);
                        });
                        ui.vertical(|ui| {
                            // Auto loudness is a toggle: ON maintains
                            // the LUFS target, OFF is manual gain.
                            if big_switch(ui, "Auto loudness",
                                    params.auto_loudness_on.value(), 156.0) {
                                {
                                    let undo_id = egui::Id::new("mr_undo_stack");
                                    let mut stack = ctx.data(|d| d.get_temp::<
                                        Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                        .unwrap_or_default();
                                    stack.push((comp_snapshot(&params), auto_eq,
                                                params.output_gain.value(),
                                                params.eq_gains()));
                                    if stack.len() > 20 { stack.remove(0); }
                                    ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                                }
                                let on = !params.auto_loudness_on.value();
                                setter.begin_set_parameter(&params.auto_loudness_on);
                                setter.set_parameter(&params.auto_loudness_on, on);
                                setter.end_set_parameter(&params.auto_loudness_on);
                                if let Ok(mut s) = shared.lock() {
                                    s.status = if on {
                                        format!("Auto loudness learning — play through; it locks at {:.0} LUFS when settled.", params.target_lufs.value())
                                    } else {
                                        "Auto loudness off — output gain is manual.".into()
                                    };
                                }
                            }
                            {
                                let done = ctx.data(|d| d.get_temp::<bool>(
                                    egui::Id::new("mr_done_loud")))
                                    .unwrap_or(false);
                                if params.auto_loudness_on.value() || done {
                                    let frac = ctx.data(|d|
                                        d.get_temp::<f32>(
                                            egui::Id::new("mr_prog_loud")))
                                        .unwrap_or(0.0);
                                    progress_bar(ui, "Loudness", frac,
                                        done && !params.auto_loudness_on.value(),
                                        150.0);
                                }
                            }
                            ui.add_space(6.0);
                            // Soft clip to reach target (default
                            // off): Auto Loudness may raise clip
                            // drive when the ceiling is the limit.
                            ui.horizontal(|ui| {
                                toggle(ui, setter,
                                    &params.soft_clip_target, "");
                                ui.label(egui::RichText::new(
                                    "Soft clip\nto target")
                                    .color(MUTED).size(10.0));
                            }).response.on_hover_text(
                                "During Auto Loudness learning, if the limiter ceiling keeps loudness below target, raise soft-clip drive (max 6 dB) instead of only output gain. Off by default.");
                            ui.horizontal(|ui| {
                                toggle(ui, setter, &params.mono_check, "Mono");
                                ui.label(egui::RichText::new(format!(
                                    "corr {correlation:+.2}"))
                                    .color(if correlation < 0.0 { PINK }
                                           else if correlation < 0.3 { accent() }
                                           else { steel() })
                                    .size(11.0).monospace());
                            });
                            if correlation < 0.0 {
                                ui.label(egui::RichText::new(
                                    "Negative correlation — mono will lose level/cancel.")
                                    .color(PINK).size(10.0));
                            }
                            let reset_active = flash_active(ctx, "mr_reset_flash", 1.5);
                            if engaged_button(ui, "Reset meters", reset_active).clicked() {
                                if let Ok(mut s) = shared.lock() {
                                    s.reset_analysis = true;
                                    s.status = "Meters reset.".into();
                                    diag::log_line(
                                        "action result: Reset meters ok".into());
                                }
                                mark_flash(ctx, "mr_reset_flash");
                            }
                        });
                        ui.separator();
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("COMPRESSORS HITTING (GR dB)")
                                .color(MUTED).size(9.5));
                            let peak_id = egui::Id::new("mr_gr_peaks");
                            let mut peaks = ctx.data(|d| d.get_temp::<[f32; 6]>(peak_id))
                                .unwrap_or([0.0; 6]);
                            gr_strip(ui, &[
                                ("MB Low", mb_gr[0]), ("MB L-Mid", mb_gr[1]),
                                ("MB H-Mid", mb_gr[2]), ("MB High", mb_gr[3]),
                                ("Glue", bus_gr), ("Limiter", lim_gr),
                            ], &mut peaks);
                            ctx.data_mut(|d| d.insert_temp(peak_id, peaks));
                            lufs_history(ui, ctx, short_term, 276.0);
                        });
                    });
                });

                // LEFT: reference match (full height)
                // Platform fade text for Target LUFS detent.
                {
                    let changed_at = ctx.data(|d| d.get_temp::<f64>(
                        egui::Id::new("mr_target_changed_at")));
                    if let Some(at) = changed_at {
                        let age = ctx.input(|i| i.time) - at;
                        if age < 2.5 {
                            let alpha = (1.0 - (age / 2.5) as f32)
                                .clamp(0.0, 1.0);
                            let t = params.target_lufs.value();
                            let label = match t.round() as i32 {
                                -19 => "-19 LUFS · Spotify Quiet",
                                -16 => "-16 LUFS · Apple Music",
                                -15 => "-15 LUFS · Deezer",
                                -14 => "-14 LUFS · Spotify / YouTube / Amazon / Tidal",
                                -11 => "-11 LUFS · Spotify Loud",
                                -9 => "-9 LUFS · CD / club",
                                _ => "",
                            };
                            if !label.is_empty() {
                                let br = rect(lay.bridge);
                                ui.painter().text(
                                    egui::pos2(br.center().x, br.top() + 14.0),
                                    egui::Align2::CENTER_CENTER, label,
                                    egui::FontId::proportional(13.0),
                                    steel().gamma_multiply(alpha));
                            }
                            ctx.request_repaint_after(
                                std::time::Duration::from_millis(50));
                        }
                    }
                }
                section_at(ui, rect(lay.left),
                    if rs_mode { "01 · Fractured Match EQ" } else { "01 · Reference Match EQ" }, |ui| {
                    ui.horizontal(|ui| {
                        if engaged_button(ui, "Load reference…", reference.is_some()).clicked() {
                            let shared2 = shared.clone();
                            // Capture mode name: thread_local theme
                            // does not cross into the dialog thread.
                            let auto_label = auto_name();
                            std::thread::spawn(move || {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Audio", &["mp3", "wav", "flac"])
                                    .pick_file()
                                {
                                    let t0 = std::time::Instant::now();
                                    let ext = path.extension()
                                        .and_then(|e| e.to_str()).unwrap_or("")
                                        .to_ascii_lowercase();
                                    match load_reference(&path) {
                                        Ok(info) => {
                                            diag::log_line(format!(
                                                "reference loaded: '{}' fmt={} ({:.1} LUFS, {:.1} dBTP, {} Hz, {:.1} s, decode+analyze {}ms)",
                                                info.name, ext, info.integrated_lufs,
                                                info.true_peak_db, info.sample_rate,
                                                info.samples.len() as f32
                                                    / info.sample_rate.max(1.0),
                                                t0.elapsed().as_millis()));
                                            if let Ok(mut s) = shared2.lock() {
                                                s.status = format!(
                                                    "Reference loaded: {} ({:.1} LUFS). Play your song through, then flip {} on.",
                                                    info.name, info.integrated_lufs, auto_label);
                                                s.reference = Some(Arc::new(info));
                                            }
                                        }
                                        Err(e) => {
                                            diag::error(format!(
                                                "reference load failed ('{}', fmt={ext}, {}ms): {e}",
                                                path.file_name().map(|n|
                                                    n.to_string_lossy().to_string())
                                                    .unwrap_or_default(),
                                                t0.elapsed().as_millis()));
                                            if let Ok(mut s) = shared2.lock() {
                                                s.status = format!("Reference load failed: {e}");
                                            }
                                        }
                                    }
                                }
                            });
                        }
                        {
                            let ab = params.ab_ref.value();
                            if ui.add_sized([150.0, 30.0], egui::Button::new(
                                egui::RichText::new(if ab {
                                    "REFERENCE (A/B)" } else {
                                    "A/B REFERENCE" })
                                .strong().size(13.0)
                                .color(if ab { egui::Color32::from_rgb(10, 18, 30) } else { STAR }))
                                .fill(if ab { steel() } else {
                                    egui::Color32::from_rgb(30, 40, 58) }))
                                .on_hover_text("Level-matched A/B against the reference track")
                                .clicked() {
                                setter.begin_set_parameter(&params.ab_ref);
                                setter.set_parameter(&params.ab_ref, !ab);
                                setter.end_set_parameter(&params.ab_ref);
                            }
                        }
                        if let Some(r) = &reference {
                            ui.label(egui::RichText::new(format!(
                                "Ref: {:.1} LUFS · {:.1} dBTP", r.2, r.4))
                                .color(steel()).size(12.0).strong());
                        }
                    });
                    // Interstellar Auto row: switch + description beside it,
                    // aligned with the switch (no orphan sublabel
                    // under the buttons row).
                    ui.horizontal(|ui| {
                        // Reality Shift Mode: hero Interstellar
                        // Auto. Normal mode: plain Full Auto switch.
                        let auto_clicked = if rs_mode {
                            hero_switch(ui, params.auto_on.value(),
                                        layout::HERO_SWITCH_W,
                                        "INTERSTELLAR AUTO")
                        } else {
                            big_switch(ui, "Full Auto",
                                       params.auto_on.value(),
                                       layout::HERO_SWITCH_W)
                        };
                        if auto_clicked {
                            {
                                    let undo_id = egui::Id::new("mr_undo_stack");
                                    let mut stack = ctx.data(|d| d.get_temp::<
                                        Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                        .unwrap_or_default();
                                    stack.push((comp_snapshot(&params), auto_eq,
                                                params.output_gain.value(),
                                                params.eq_gains()));
                                    if stack.len() > 20 { stack.remove(0); }
                                    ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                                }
                                let on = !params.auto_on.value();
                            setter.begin_set_parameter(&params.auto_on);
                            setter.set_parameter(&params.auto_on, on);
                            setter.end_set_parameter(&params.auto_on);
                            if !on {
                                diag::log_line(format!(
                                    "{} switched off by user after {:.1}s learning",
                                    auto_name(),
                                    elapsed_since(ctx,
                                        "mr_auto_learn_start")));
                                if let Ok(mut s) = shared.lock() {
                                    s.status = format!("{} off — manual control. Settings stay where they are.", auto_name());
                                }
                            }
                        }
                        ui.vertical(|ui| {
                            ui.add_space(2.0);
                            ui.label(egui::RichText::new(
                                "Learn from reference:")
                                .color(accent_light()).size(11.5).strong())
                                .on_hover_text("Full-chain learn-then-lock: matches EQ to the reference and dials multiband + glue while the song plays, then locks and switches off. 'Auto match EQ only' below learns just the EQ.");
                            ui.label(egui::RichText::new(
                                "EQ + compressors, then lock")
                                .color(MUTED).size(11.0));
                        });
                    });
                    ui.horizontal(|ui| {
                        let learn_id = egui::Id::new("mr_learn_eq");
                        let learning = ctx.data(|d| d.get_temp::<bool>(learn_id))
                            .unwrap_or(false);
                        if engaged_button(ui,
                            if learning { "Auto match EQ only — learning…" } else { "Auto match EQ only" },
                            learning)
                            .on_hover_text(format!("EQ only: learns the reference curve match live, overriding manual node gains (Undo restores them), then locks. The {} switch learns EQ + multiband + glue together.", auto_name()))
                            .clicked() {
                            if reference.is_none() && !learning {
                                diag::log_line(
                                    "Auto match pressed with no reference loaded".into());
                                // Nothing to match against: explain,
                                // don't start a learn that can never
                                // settle (and never crash the host).
                                if let Ok(mut sh) = shared.lock() {
                                    sh.status = "Load a reference track first — Auto match EQ learns from it.".into();
                                }
                            } else {
                            // Direct learn (wizards removed —
                            // they crashed Shawn's DAW): press ->
                            // progress bar + live adjustment ->
                            // settle/lock. Undo snapshot first.
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            if learning {
                                diag::log_line(format!(
                                    "Auto match stopped by user after {:.1}s learning",
                                    elapsed_since(ctx, "mr_learn_eq_start")));
                            } else {
                                diag::log_line(
                                    "Auto match learning started".into());
                            }
                            let learn_now = ctx.input(|i| i.time);
                            ctx.data_mut(|d| {
                                let on = !learning;
                                d.insert_temp(learn_id, on);
                                if on {
                                    d.insert_temp(egui::Id::new(
                                        "mr_learn_eq_start"),
                                        learn_now);
                                    d.insert_temp(egui::Id::new(
                                        "mr_learn_eq_stable"), 0u8);
                                    d.insert_temp(egui::Id::new(
                                        "mr_done_eq"), false);
                                }
                            });
                            }
                        }
                        if reference.is_some()
                            && engaged_button(ui, "Remove reference", false).clicked() {
                            // Clear reference analysis/curve/A-B;
                            // settings (incl. auto EQ) stay.
                            diag::log_line("reference removed".into());
                            if let Ok(mut sh) = shared.lock() {
                                sh.reference = None;
                                sh.status = "Reference removed. Settings stay.".into();
                            }
                            ctx.data_mut(|d| d.insert_temp(learn_id, false));
                            setter.begin_set_parameter(&params.ab_ref);
                            setter.set_parameter(&params.ab_ref, false);
                            setter.end_set_parameter(&params.ab_ref);
                        }
                        if let Some((name, _c, ref_lufs, _, _)) = &reference {
                            ui.label(egui::RichText::new(format!(
                                "{name} · {ref_lufs:.1} LUFS"))
                                .color(steel()).size(11.0));
                        } else {
                            ui.label(egui::RichText::new(format!(
                                "Load a reference, play through, flip {} on.", auto_name()))
                                .color(MUTED).size(11.0));
                        }
                    });
                    {
                        let done = ctx.data(|d| d.get_temp::<bool>(
                            egui::Id::new("mr_done_auto"))).unwrap_or(false);
                        if params.auto_on.value() || done {
                            progress_bar(ui, auto_name(),
                                stored_progress(ctx, "mr_auto_learn_start",
                                    "mr_auto_stable", 20.0, analyzed),
                                done && !params.auto_on.value(), 300.0);
                        }
                        let eq_done = ctx.data(|d| d.get_temp::<bool>(
                            egui::Id::new("mr_done_eq"))).unwrap_or(false);
                        let eq_learning = ctx.data(|d| d.get_temp::<bool>(
                            egui::Id::new("mr_learn_eq"))).unwrap_or(false);
                        if eq_learning || eq_done {
                            progress_bar(ui, "Auto match",
                                stored_progress(ctx, "mr_learn_eq_start",
                                    "mr_learn_eq_stable", 15.0, analyzed),
                                eq_done && !eq_learning, 300.0);
                        }
                    }
                    ui.add_space(4.0);
                    curve_graph(ui, setter, &params, &input_curve,
                        reference.as_ref().map(|(_, c, _, _, _)| c), &auto_eq,
                        params.eq_amount.value(), &params.eq_gains(),
                        &live_modes, &mb_gr, layout::LEFT_GRAPH_H);
                    // Selected-node controls: EVERY field editable
                    // (Shawn): section prev/next, type dropdown,
                    // freq/gain/Q DragValues (type exact or scrub).
                    {
                        let mut sel = ctx.data(|d| d.get_temp::<usize>(
                            egui::Id::new("mr_eq_selected"))).unwrap_or(3)
                            .min(EQ_BANDS - 1);
                        let type_params = [&params.eqt1, &params.eqt2, &params.eqt3,
                            &params.eqt4, &params.eqt5, &params.eqt6,
                            &params.eqt7, &params.eqt8];
                        let freq_params = [&params.eqf1, &params.eqf2,
                            &params.eqf3, &params.eqf4, &params.eqf5,
                            &params.eqf6, &params.eqf7, &params.eqf8];
                        let gain_params = [&params.eq1, &params.eq2,
                            &params.eq3, &params.eq4, &params.eq5,
                            &params.eq6, &params.eq7, &params.eq8];
                        let q_params = [&params.eqq1, &params.eqq2,
                            &params.eqq3, &params.eqq4, &params.eqq5,
                            &params.eqq6, &params.eqq7, &params.eqq8];
                        ui.horizontal(|ui| {
                            if engaged_button(ui, "<", false).clicked() {
                                sel = (sel + EQ_BANDS - 1) % EQ_BANDS;
                            }
                            ui.label(egui::RichText::new(format!(
                                "Section {}", sel + 1))
                                .color(STAR).size(12.0).strong());
                            if engaged_button(ui, ">", false).clicked() {
                                sel = (sel + 1) % EQ_BANDS;
                            }
                            ctx.data_mut(|d| d.insert_temp(
                                egui::Id::new("mr_eq_selected"), sel));
                            let mut ty = params.eq_types()[sel];
                            egui::ComboBox::from_id_salt("mr_eq_type")
                                .selected_text(match ty {
                                    1 => "Low shelf", 2 => "High shelf",
                                    _ => "Bell" })
                                .width(92.0)
                                .show_ui(ui, |ui| {
                                    for (v, name) in [(0, "Bell"),
                                        (1, "Low shelf"), (2, "High shelf")] {
                                        if ui.selectable_value(&mut ty, v, name)
                                            .clicked() {
                                            setter.begin_set_parameter(type_params[sel]);
                                            setter.set_parameter(type_params[sel], v as f32);
                                            setter.end_set_parameter(type_params[sel]);
                                        }
                                    }
                                });
                            let mut freq = params.eq_freqs()[sel];
                            ui.label(egui::RichText::new("Hz")
                                .color(MUTED).size(10.5));
                            if ui.add(egui::DragValue::new(&mut freq)
                                .range(30.0..=18000.0).speed(4.0)
                                .max_decimals(0)).changed() {
                                setter.begin_set_parameter(freq_params[sel]);
                                setter.set_parameter(freq_params[sel], freq);
                                setter.end_set_parameter(freq_params[sel]);
                            }
                            let mut gain = params.eq_gains()[sel];
                            ui.label(egui::RichText::new("dB")
                                .color(MUTED).size(10.5));
                            if ui.add(egui::DragValue::new(&mut gain)
                                .range(-12.0..=12.0).speed(0.05)
                                .fixed_decimals(1)).changed() {
                                setter.begin_set_parameter(gain_params[sel]);
                                setter.set_parameter(gain_params[sel], gain);
                                setter.end_set_parameter(gain_params[sel]);
                            }
                            let mut q = params.eq_qs()[sel];
                            ui.label(egui::RichText::new("Q")
                                .color(MUTED).size(10.5));
                            if ui.add(egui::DragValue::new(&mut q)
                                .range(0.4..=8.0).speed(0.02)
                                .fixed_decimals(2)).changed() {
                                setter.begin_set_parameter(q_params[sel]);
                                setter.set_parameter(q_params[sel], q);
                                setter.end_set_parameter(q_params[sel]);
                            }
                        });
                        ui.horizontal(|ui| {
                            let mode = params.analyzer_mode.value().round() as i32;
                            ui.label(egui::RichText::new("Analyzer")
                                .color(MUTED).size(10.5));
                            for (m, name) in [(1, "L+R sum"), (2, "L/R"),
                                              (3, "S/M"), (0, "Off")] {
                                if engaged_button(ui, name, mode == m).clicked() {
                                    setter.begin_set_parameter(&params.analyzer_mode);
                                    setter.set_parameter(&params.analyzer_mode, m as f32);
                                    setter.end_set_parameter(&params.analyzer_mode);
                                }
                            }
                            // Dynamic EQ for selected section:
                            // threshold + range (0 = off).
                            let dyn_thr = [&params.dyn1_thr, &params.dyn2_thr,
                                &params.dyn3_thr, &params.dyn4_thr,
                                &params.dyn5_thr, &params.dyn6_thr,
                                &params.dyn7_thr, &params.dyn8_thr];
                            let dyn_rng = [&params.dyn1_rng, &params.dyn2_rng,
                                &params.dyn3_rng, &params.dyn4_rng,
                                &params.dyn5_rng, &params.dyn6_rng,
                                &params.dyn7_rng, &params.dyn8_rng];
                            let (mut dthr, mut drng) =
                                params.dyn_params()[sel];
                            ui.label(egui::RichText::new("Dyn thr")
                                .color(MUTED).size(10.5));
                            if ui.add(egui::DragValue::new(&mut dthr)
                                .range(-48.0..=0.0).speed(0.2)
                                .fixed_decimals(0)).changed() {
                                setter.begin_set_parameter(dyn_thr[sel]);
                                setter.set_parameter(dyn_thr[sel], dthr);
                                setter.end_set_parameter(dyn_thr[sel]);
                            }
                            ui.label(egui::RichText::new("range")
                                .color(MUTED).size(10.5));
                            if ui.add(egui::DragValue::new(&mut drng)
                                .range(-12.0..=12.0).speed(0.05)
                                .fixed_decimals(1)).changed() {
                                setter.begin_set_parameter(dyn_rng[sel]);
                                setter.set_parameter(dyn_rng[sel], drng);
                                setter.end_set_parameter(dyn_rng[sel]);
                            }
                        });
                        ui.add_space(2.0);
                        ui.label(egui::RichText::new(
                            "Click curve: move nearest band · Shift-drag: fine · scroll node: Q")
                            .color(MUTED).size(9.5));
                    }
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        knob(ui, setter, &params.eq_amount, "Amount", 50.0);
                        // NOT ui.separator(): in a horizontal layout
                        // it expands to the full remaining height,
                        // pushing the caption below the section clip
                        // (Shawn: white spots = clipped letter tops
                        // at the bottom-left, both modes).
                        ui.add_space(10.0);
                        // Band gains at a glance (node values; the
                        // old fader row duplicated these — removed,
                        // Shawn: "what is this for if the
                        // parametric EQ already exists").
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new("Band gains (node + auto × Amount)")
                                .color(MUTED).size(10.0).strong());
                            let labels = ["60", "150", "400", "1k",
                                          "2.5k", "5k", "8k", "12k"];
                            for row in 0..2 {
                                ui.horizontal(|ui| {
                                    for i in row * 4..row * 4 + 4 {
                                        let g = params.eq_gains()[i]
                                            + auto_eq[i]
                                                * params.eq_amount.value();
                                        ui.add_sized([76.0, 16.0],
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "{} {:+.1}", labels[i], g))
                                                .color(if g.abs() < 0.05 {
                                                    MUTED } else { STAR })
                                                .size(11.0).monospace()));
                                    }
                                });
                            }
                            ui.label(egui::RichText::new(
                                "Amount blends the auto correction; drag nodes to fine-tune.")
                                .color(MUTED).size(10.0));
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new("Drag nodes: frequency/gain · scroll node: Q · double-click node: reset")
                        .color(MUTED).size(9.5));
                });

                // MIDDLE: multiband 330 + glue 302
                section_at(ui, rect(lay.mid_top),
                    if rs_mode { "02 · Atomic Multiband Compressor" } else { "02 · Multiband Compressor" }, |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, setter, &params.mb_on, "");
                        let learn_id = egui::Id::new("mr_learn_mb");
                        let learning = ctx.data(|d| d.get_temp::<bool>(learn_id))
                            .unwrap_or(false);
                        if engaged_button(ui,
                            if learning { "Auto suggest learning…" } else { "Auto suggest" },
                            learning).clicked() {
                            // Direct learn (wizards removed —
                            // they crashed Shawn's DAW): press ->
                            // progress bar + live adjustment ->
                            // settle/lock. Undo snapshot first.
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            if learning {
                                diag::log_line(format!(
                                    "Multiband auto suggest stopped by user after {:.1}s learning",
                                    elapsed_since(ctx, "mr_learn_mb_start")));
                            } else {
                                diag::log_line(
                                    "Multiband auto suggest learning started".into());
                            }
                            let learn_now = ctx.input(|i| i.time);
                            ctx.data_mut(|d| {
                                let on = !learning;
                                d.insert_temp(learn_id, on);
                                if on {
                                    d.insert_temp(egui::Id::new(
                                        "mr_learn_mb_start"),
                                        learn_now);
                                    d.insert_temp(egui::Id::new(
                                        "mr_learn_mb_stable"), 0u8);
                                    d.insert_temp(egui::Id::new(
                                        "mr_done_mb"), false);
                                }
                            });
                        }
                        {
                            let done = ctx.data(|d| d.get_temp::<bool>(
                                egui::Id::new("mr_done_mb")))
                                .unwrap_or(false);
                            if learning || done {
                                progress_bar(ui, "Multiband",
                                    stored_progress(ctx,
                                        "mr_learn_mb_start",
                                        "mr_learn_mb_stable", 15.0,
                                        analyzed),
                                    done && !learning, 150.0);
                            } else if params.auto_on.value() {
                                progress_bar(ui, auto_name(),
                                    stored_progress(ctx,
                                        "mr_auto_learn_start",
                                        "mr_auto_stable", 20.0, analyzed),
                                    false, 150.0);
                            }
                        }
                    });
                    let labels = ["Low", "Low-mid", "High-mid", "High"];
                    let thr_params = [&params.mb1_thr, &params.mb2_thr, &params.mb3_thr, &params.mb4_thr];
                    let ratio_params = [&params.mb1_ratio, &params.mb2_ratio, &params.mb3_ratio, &params.mb4_ratio];
                    ui.horizontal_top(|ui| {
                        for band in 0..4 {
                            cell(ui, 100.0, 240.0, |ui| {
                                ui.label(egui::RichText::new(labels[band])
                                    .color(STAR).strong().size(11.0));
                                knob(ui, setter, thr_params[band], "Threshold", 50.0);
                                knob(ui, setter, ratio_params[band], "Ratio", 50.0);
                                gr_meter(ui, mb_gr[band], 76.0);
                                ui.label(egui::RichText::new(
                                    format!("GR {:.1} dB", mb_gr[band]))
                                    .color(MUTED).size(9.5).monospace());
                                ui.label(egui::RichText::new(
                                    format!("Makeup +{:.1}",
                                        params.mb_makeup()[band]))
                                    .color(MUTED).size(9.5).monospace());
                            });
                        }
                    });
                });

                section_at(ui, rect(lay.mid_bottom),
                    if rs_mode { "03 · Elephant Glue + Soft Clip" } else { "03 · Glue + Soft Clip" }, |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, setter, &params.bus_on, "Glue compressor");
                        let learn_id = egui::Id::new("mr_learn_glue");
                        let learning = ctx.data(|d| d.get_temp::<bool>(learn_id))
                            .unwrap_or(false);
                        if engaged_button(ui,
                            if learning { "Auto suggest learning…" } else { "Auto suggest" },
                            learning).clicked() {
                            // Direct learn (wizards removed —
                            // they crashed Shawn's DAW): press ->
                            // progress bar + live adjustment ->
                            // settle/lock. Undo snapshot first.
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32, [f32; EQ_BANDS])>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value(),
                                            params.eq_gains()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            if learning {
                                diag::log_line(format!(
                                    "Glue auto suggest stopped by user after {:.1}s learning",
                                    elapsed_since(ctx, "mr_learn_glue_start")));
                            } else {
                                diag::log_line(
                                    "Glue auto suggest learning started".into());
                            }
                            let learn_now = ctx.input(|i| i.time);
                            ctx.data_mut(|d| {
                                let on = !learning;
                                d.insert_temp(learn_id, on);
                                if on {
                                    d.insert_temp(egui::Id::new(
                                        "mr_learn_glue_start"),
                                        learn_now);
                                    d.insert_temp(egui::Id::new(
                                        "mr_learn_glue_stable"), 0u8);
                                    d.insert_temp(egui::Id::new(
                                        "mr_done_glue"), false);
                                }
                            });
                        }
                        {
                            let done = ctx.data(|d| d.get_temp::<bool>(
                                egui::Id::new("mr_done_glue")))
                                .unwrap_or(false);
                            if learning || done {
                                progress_bar(ui, "Glue",
                                    stored_progress(ctx,
                                        "mr_learn_glue_start",
                                        "mr_learn_glue_stable", 15.0,
                                        analyzed),
                                    done && !learning, 150.0);
                            } else if params.auto_on.value() {
                                progress_bar(ui, auto_name(),
                                    stored_progress(ctx,
                                        "mr_auto_learn_start",
                                        "mr_auto_stable", 20.0, analyzed),
                                    false, 150.0);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        knob(ui, setter, &params.bus_thr, "Threshold", 50.0);
                        knob(ui, setter, &params.bus_ratio, "Ratio", 50.0);
                        knob(ui, setter, &params.bus_attack, "Attack", 50.0);
                        knob(ui, setter, &params.bus_release, "Release", 50.0);
                        knob(ui, setter, &params.clip_drive,
                            if rs_mode { "Pineapple Drive" } else { "Drive" }, 50.0);
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_sized([64.0, 14.0], egui::Label::new(
                            egui::RichText::new("Glue GR").color(MUTED).size(10.5)));
                        gr_meter(ui, bus_gr, 280.0);
                        ui.label(egui::RichText::new(format!("{bus_gr:.1} dB"))
                            .color(STAR).size(10.5).monospace());
                    });
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(
                        "Gentle glue, then soft clipping for perceived loudness — never hard clipping.")
                        .color(MUTED).size(10.5));
                });

                // RIGHT: front end 254 + room 170 + app 200
                section_at(ui, rect(lay.right_top),
                    if rs_mode { "04 · Zero Oxygen Front End" } else { "04 · Front End" }, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(78.0, 96.0),
                            egui::Layout::top_down(egui::Align::Center), |ui| {
                            toggle(ui, setter, &params.hpf_on, "");
                            knob(ui, setter, &params.hpf_freq, "Low cut", 44.0);
                        });
                        ui.separator();
                        ui.allocate_ui_with_layout(egui::vec2(222.0, 96.0),
                            egui::Layout::top_down(egui::Align::Center), |ui| {
                            toggle(ui, setter, &params.lowpass_on, "");
                            ui.horizontal_top(|ui| {
                                knob(ui, setter, &params.lowpass_freq, "Cut Off", 44.0);
                                knob(ui, setter, &params.lowpass_res, "Resonance", 44.0);
                                knob(ui, setter, &params.lowpass_gain, "Gain", 44.0);
                            });
                        });
                    });
                    ui.add_space(4.0);
                    frontend_curve(ui, params.hpf_on.value(), params.hpf_freq.value(),
                        params.lowpass_on.value(), params.lowpass_freq.value(),
                        params.lowpass_res.value(), &live_spectrum);
                });

                section_at(ui, rect(lay.right_mid),
                    if rs_mode { "05 · Moonlight Room Corrector" } else { "05 · Room Corrector" }, |ui| {
                    ui.horizontal(|ui| {
                        let on = params.room_on.value();
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(84.0, 78.0), egui::Sense::click());
                        if response.clicked() {
                            setter.begin_set_parameter(&params.room_on);
                            setter.set_parameter(&params.room_on, !on);
                            setter.end_set_parameter(&params.room_on);
                        }
                        let painter = ui.painter();
                        let c = egui::pos2(rect.center().x, rect.top() + 28.0);
                        if on {
                            painter.circle_stroke(c, 26.0,
                                egui::Stroke::new(1.0, accent().gamma_multiply(0.5)));
                        }
                        painter.circle_filled(c, 23.0,
                            egui::Color32::from_rgb(30, 32, 35));
                        painter.circle_stroke(c, 23.0, egui::Stroke::new(2.5,
                            if on { accent_light() } else { MUTED.gamma_multiply(0.6) }));
                        let col = if on { STAR } else { MUTED };
                        for i in 0..24 {
                            let a0 = -std::f32::consts::FRAC_PI_2 + 0.6
                                + (std::f32::consts::TAU - 1.2) * i as f32 / 24.0;
                            let a1 = -std::f32::consts::FRAC_PI_2 + 0.6
                                + (std::f32::consts::TAU - 1.2) * (i + 1) as f32 / 24.0;
                            painter.line_segment(
                                [c + egui::vec2(a0.cos(), a0.sin()) * 11.0,
                                 c + egui::vec2(a1.cos(), a1.sin()) * 11.0],
                                egui::Stroke::new(3.0, col));
                        }
                        painter.line_segment(
                            [c + egui::vec2(0.0, -15.0), c + egui::vec2(0.0, -3.0)],
                            egui::Stroke::new(3.0, col));
                        painter.text(egui::pos2(c.x, rect.bottom() - 9.0),
                            egui::Align2::CENTER_CENTER,
                            if on { "ENGAGED" } else { "OFF" },
                            egui::FontId::proportional(10.0),
                            if on { accent_light() } else { MUTED });
                        ui.allocate_ui_with_layout(egui::vec2(228.0, 78.0),
                            egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.label(egui::RichText::new(
                                "Corrects your room while you mix/master.")
                                .color(STAR).size(11.0));
                            ui.label(egui::RichText::new(
                                "Auto-bypassed during offline render — never prints.")
                                .color(PINK).size(11.0));
                        });
                    });
                    // Room settings knobs (real params; defaults are
                    // his TB EQ notch 120 Hz / -15 dB / Q 10).
                    ui.horizontal_top(|ui| {
                        knob(ui, setter, &params.room_freq, "Frequency", 32.0);
                        knob(ui, setter, &params.room_gain, "Gain", 32.0);
                        knob(ui, setter, &params.room_q, "Q", 32.0);
                    });
                });

                section_at(ui, rect(lay.right_bottom),
                    "App", |ui| {
                    if standalone {
                        // Diagnostics status line, always
                        // visible: version, last check, result.
                        // A longer update message (staged,
                        // failed) takes the same single slot.
                        let diag_line = if update_status.is_empty() {
                            if update_last_check.is_empty() {
                                format!("v{VERSION} \u{b7} checking for updates\u{2026}")
                            } else {
                                format!("v{VERSION} \u{b7} checked {} \u{b7} {}",
                                        update_last_check,
                                        update_last_result)
                            }
                        } else {
                            update_status.clone()
                        };
                        ui.label(egui::RichText::new(&diag_line).color(steel()).size(11.0));
                        let (check_locked, row_locked) =
                            updater_locks(update_busy, update_staged);
                        if update_busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.add(egui::ProgressBar::new(0.5)
                                    .animate(true)
                                    .desired_width(140.0));
                                ui.label(egui::RichText::new(
                                    if update_status.is_empty() {
                                        "Working\u{2026}"
                                    } else { &update_status })
                                    .color(steel()).size(11.0));
                            });
                        }
                        // Changelog note after an update,
                        // dismissible, in the offer-row slot.
                        if update_available.is_none() {
                            if let Some(previous) = &changelog_note {
                                let previous = previous.clone();
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format!(
                                        "Updated from v{previous} to v{VERSION}."))
                                        .color(steel()).size(11.0));
                                    if engaged_button(ui, "What's new", true)
                                        .clicked() {
                                        let msg = match updater::open_changelog(VERSION) {
                                            Ok(()) => { diag::log_line(
                                                    "changelog opened".into());
                                                None }
                                            Err(e) => Some(e),
                                        };
                                        if let Ok(mut sh) = shared.lock() {
                                            sh.changelog_note = None;
                                            if let Some(e) = msg {
                                                sh.update_status = e;
                                            }
                                        }
                                    }
                                    if engaged_button(ui, "Dismiss", false)
                                        .clicked() {
                                        diag::log_line(
                                            "changelog note dismissed".into());
                                        if let Ok(mut sh) = shared.lock() {
                                            sh.changelog_note = None;
                                        }
                                    }
                                });
                            }
                        }
                        // Update row: automatic update is the
                        // default, so this row only appears
                        // while an update is staged (audio
                        // playing) or an install failed. Update
                        // now installs immediately, Dismiss
                        // hides the row (the staged install
                        // still happens when quiet or on next
                        // opening), Manual opens the release
                        // page. The Check / Reinstall row below
                        // always renders.
                        if let Some(info) = &update_available {
                            let info = info.clone();
                            ui.horizontal(|ui| {
                                if updater_button(ui,
                                        if update_busy { "Working\u{2026}" }
                                        else { "Update now" },
                                        true, row_locked)
                                    .clicked()
                                    && try_lock_updater_force(&shared) {
                                    diag::log_line(format!(
                                        "update install started (v{} -> v{})",
                                        VERSION, info.version));
                                    let shared2 = shared.clone();
                                    let params2 = params.clone();
                                    let info2 = info.clone();
                                    std::thread::spawn(move || {
                                        write_update_snapshot(&params2);
                                        match updater::install_update(&info2) {
                                            Ok(()) => {
                                                diag::log_line(format!(
                                                    "update downloaded and verified (v{}); closing to install",
                                                    info2.version));
                                                diag::flush_force();
                                                if let Ok(mut sh) = shared2.lock() {
                                                    sh.update_status =
                                                        "Installing update \u{2014} the app will close and reopen.".into();
                                                }
                                                std::thread::sleep(
                                                    std::time::Duration::from_millis(400));
                                                // Helper waits for this
                                                // exit, installs silently
                                                // and elevated, relaunches.
                                                std::process::exit(0);
                                            }
                                            Err(e) => {
                                                diag::error(format!(
                                                    "update install failed: {e}"));
                                                diag::log_line(
                                                    "updater buttons unlocked: update failed".into());
                                                if let Ok(mut sh) = shared2.lock() {
                                                    sh.update_busy = false;
                                                    sh.update_staged = false;
                                                    sh.update_status = format!(
                                                        "Update failed: {e} Use Manual to download it yourself.");
                                                }
                                            }
                                        }
                                    });
                                }
                                if updater_button(ui, "Dismiss", false,
                                        row_locked)
                                    .clicked() && !update_busy {
                                    diag::log_line(format!(
                                        "update offer dismissed (v{})",
                                        info.version));
                                    if let Ok(mut sh) = shared.lock() {
                                        sh.update_available = None;
                                        sh.update_status =
                                            "Dismissed \u{2014} the update will still install automatically at the next idle moment or on next opening.".into();
                                    }
                                }
                                if updater_button(ui, "Manual", false,
                                        row_locked)
                                    .clicked() && !update_busy {
                                    let msg = match updater::open_release_page(&info) {
                                        Ok(()) => { diag::log_line(
                                                "manual update: release page opened".into());
                                            "Opened the release page \u{2014} download the installer there, close this app and your DAW, then run it.".to_string() }
                                        Err(e) => { diag::error(format!(
                                                "manual update: opening release page failed: {e}"));
                                            e }
                                    };
                                    if let Ok(mut sh) = shared.lock() {
                                        sh.update_status = msg;
                                    }
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            if updater_button(ui,
                                    if update_busy { "Working\u{2026}" }
                                    else { "Check for updates" },
                                    flash_active(ctx, "mr_check_flash", 2.0),
                                    check_locked).clicked()
                                && try_lock_updater(&shared,
                                    "Checking for updates\u{2026}") {
                                mark_flash(ctx, "mr_check_flash");
                                diag::log_line(
                                    "update check (manual): started".into());
                                let shared2 = shared.clone();
                                let params2 = params.clone();
                                std::thread::spawn(move || {
                                    match updater::check_for_update(VERSION) {
                                        Ok(outcome) if outcome.available() => {
                                            diag::log_line(format!(
                                                "update check (manual): update available (latest v{}, {})",
                                                outcome.info.version,
                                                diag::short_fingerprint(&outcome.info.fingerprint())));
                                            // Manual check, automatic
                                            // install: same path as
                                            // the opening/periodic
                                            // check (stages while
                                            // audio is playing).
                                            auto_apply_update(&shared2,
                                                &params2, outcome.info);
                                        }
                                        Ok(outcome) => {
                                            diag::log_line(format!(
                                                "update check (manual): up to date (latest v{}, {})",
                                                outcome.info.version,
                                                diag::short_fingerprint(&outcome.info.fingerprint())));
                                            let line = record_check(
                                                &shared2, "up to date");
                                            set_update_state(&shared2,
                                                false, None, line);
                                        }
                                        Err(e) => {
                                            diag::error(format!(
                                                "update check (manual) failed: {e}"));
                                            let line = record_check(
                                                &shared2, "check failed");
                                            set_update_state(&shared2,
                                                false, None, format!(
                                                "{line}: {e}"));
                                        }
                                    }
                                });
                            }
                            if updater_button(ui,
                                    if update_busy { "Working\u{2026}" }
                                    else { "Reinstall / patch" },
                                    flash_active(ctx, "mr_reinstall_flash", 3.0),
                                    check_locked).clicked()
                                && try_lock_updater(&shared,
                                    "Downloading and verifying update\u{2026}") {
                                mark_flash(ctx, "mr_reinstall_flash");
                                diag::log_line(
                                    "reinstall / patch: started".into());
                                let shared2 = shared.clone();
                                let params2 = params.clone();
                                std::thread::spawn(move || {
                                    // Reinstall forces the latest
                                    // build even at the same
                                    // version/fingerprint, but
                                    // never downgrades. On failure
                                    // the offered-update row
                                    // appears so Manual is one
                                    // click away.
                                    match updater::fetch_latest() {
                                        Ok(info) if updater::is_newer(
                                                VERSION, &info.version) => {
                                            diag::log_line(format!(
                                                "reinstall / patch: latest v{} is older than v{VERSION}, not downgrading",
                                                info.version));
                                            if let Ok(mut sh) = shared2.lock() {
                                                sh.update_busy = false;
                                                sh.update_staged = false;
                                                sh.update_status =
                                                    "Latest release is older than this copy \u{2014} not downgrading.".into();
                                            }
                                        }
                                        Ok(info) => {
                                            write_update_snapshot(&params2);
                                            match updater::install_update(&info) {
                                                Ok(()) => {
                                                    diag::log_line(format!(
                                                        "reinstall downloaded and verified (v{}); closing to install",
                                                        info.version));
                                                    diag::flush_force();
                                                    if let Ok(mut sh) = shared2.lock() {
                                                        sh.update_status =
                                                            "Installing update \u{2014} the app will close and reopen.".into();
                                                    }
                                                    std::thread::sleep(
                                                        std::time::Duration::from_millis(400));
                                                    std::process::exit(0);
                                                }
                                                Err(e) => {
                                                    diag::error(format!(
                                                        "reinstall install failed: {e}"));
                                                    diag::log_line(
                                                        "updater buttons unlocked: reinstall failed".into());
                                                    if let Ok(mut sh) = shared2.lock() {
                                                        sh.update_busy = false;
                                                        sh.update_staged = false;
                                                        sh.update_status = format!(
                                                            "Reinstall failed: {e} Use Manual to download it yourself.");
                                                        sh.update_available = Some(info);
                                                    }
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            diag::error(format!(
                                                "reinstall failed: {e}"));
                                            diag::log_line(
                                                "updater buttons unlocked: reinstall failed".into());
                                            if let Ok(mut sh) = shared2.lock() {
                                                sh.update_busy = false;
                                                sh.update_staged = false;
                                                sh.update_status = format!(
                                                    "Reinstall failed: {e}");
                                            }
                                        }
                                    }
                                });
                            }
                        });
                    } else {
                        ui.label(egui::RichText::new(
                            "Updates, reinstall, and screenshots live in the standalone app.")
                            .color(MUTED).size(11.0));
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        // Codec preview toggle (monitor only).
                        let codec = params.codec_on.value();
                        if engaged_button(ui,
                            if codec { "Codec preview" }
                            else { "Codec preview" }, codec)
                            .on_hover_text("Preview only: rough streaming-encode approximation (16 kHz lowpass + quantization). Monitor only, never prints in render.")
                            .clicked() {
                            setter.begin_set_parameter(&params.codec_on);
                            setter.set_parameter(&params.codec_on, !codec);
                            setter.end_set_parameter(&params.codec_on);
                        }
                        if engaged_button(ui, "Master report",
                                flash_active(ctx, "mr_report_flash", 2.0)).clicked() {
                            mark_flash(ctx, "mr_report_flash");
                            let mut txt = format!(
                                "Mastering Reality — master report\nIntegrated: {integrated:.1} LUFS (target {:.0})\nTrue peak: {true_peak:.1} dBTP (ceiling {:.1})\nOutput gain: {:.1} dB\nEQ gains: {:?}\nAuto EQ: {:?}\nReference: {}\n\nSettings:\n",
                                params.target_lufs.value(),
                                params.ceiling.value(),
                                params.output_gain.value(),
                                params.eq_gains().map(|v| (v * 10.0).round() / 10.0),
                                auto_eq.map(|v| (v * 10.0).round() / 10.0),
                                reference.as_ref().map(|r| format!(
                                    "{} ({:.1} LUFS)", r.0, r.2))
                                    .unwrap_or_else(|| "none".into()));
                            for (id, param) in float_params(&params) {
                                txt += &format!("{id} = {:.3}\n", param.value());
                            }
                            let path = updater::downloads_dir()
                                .join("mastering-reality-report.txt");
                            let msg = match std::fs::write(&path, txt) {
                                Ok(()) => { diag::log_line(
                                        "master report saved to Downloads".into());
                                    "Saved mastering-reality-report.txt to Downloads.".to_string() }
                                Err(e) => { diag::error(format!(
                                        "master report failed: {e}"));
                                    format!("Report failed: {e}") }
                            };
                            if let Ok(mut sh) = shared.lock() { sh.status = msg; }
                        }
                        if standalone {
                            if engaged_button(ui, "Screenshot",
                                    flash_active(ctx, "mr_shot_flash", 2.0)).clicked() {
                                mark_flash(ctx, "mr_shot_flash");
                                // baseview (nih-plug standalone) does not
                                // deliver egui Screenshot events, so capture
                                // the window via Win32 instead. Status is
                                // always set — success or failure, never silent.
                                if let Ok(mut s) = shared.lock() {
                                    s.status = "Capturing screenshots (main, advisor, manual)…".into();
                                }
                                // Start the set: save overlay state,
                                // close both, stage machine captures
                                // main -> advisor -> manual -> restore.
                                let shot_now = ctx.input(|i| i.time);
                                ctx.data_mut(|d| {
                                    let pa = d.get_temp::<bool>(
                                        egui::Id::new("mr_advisor_open"))
                                        .unwrap_or(false);
                                    let pm = d.get_temp::<bool>(
                                        egui::Id::new("mr_manual_open"))
                                        .unwrap_or(false);
                                    d.insert_temp(egui::Id::new(
                                        "mr_shot_prev_advisor"), pa);
                                    d.insert_temp(egui::Id::new(
                                        "mr_shot_prev_manual"), pm);
                                    d.insert_temp(egui::Id::new(
                                        "mr_advisor_open"), false);
                                    d.insert_temp(egui::Id::new(
                                        "mr_manual_open"), false);
                                    d.insert_temp(egui::Id::new(
                                        "mr_shot_stage"), 1u8);
                                    d.insert_temp(egui::Id::new("mr_shot_at"),
                                        shot_now);
                                    d.insert_temp(egui::Id::new(
                                        "mr_shot_frames"), 0u32);
                                });
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        // Album mode: per-track snapshots + loudness
                        // consistency check across tracks.
                        if engaged_button(ui, "Album: save track",
                                flash_active(ctx, "mr_album_flash", 2.0)).clicked() {
                            mark_flash(ctx, "mr_album_flash");
                            let dir = crate::presets::user_preset_dir();
                            let msg = (|| -> Result<String, String> {
                                let parent = dir.parent()
                                    .ok_or("no documents folder")?;
                                std::fs::create_dir_all(parent)
                                    .map_err(|e| e.to_string())?;
                                let path = parent.join("album-tracks.txt");
                                let mut lines: Vec<String> =
                                    std::fs::read_to_string(&path)
                                    .unwrap_or_default().lines()
                                    .map(|l| l.to_string()).collect();
                                lines.push(format!(
                                    "track{} integrated={:.1} target={:.0} gain={:.1}",
                                    lines.len() + 1, integrated,
                                    params.target_lufs.value(),
                                    params.output_gain.value()));
                                std::fs::write(&path, lines.join("\n"))
                                    .map_err(|e| e.to_string())?;
                                Ok(format!("Album: saved track {} ({:.1} LUFS).",
                                           lines.len(), integrated))
                            })().unwrap_or_else(|e| {
                                diag::error(format!("album save failed: {e}"));
                                format!("Album save failed: {e}") });
                            diag::log_line(format!(
                                "action result: Album save track: {msg}"));
                            if let Ok(mut sh) = shared.lock() { sh.status = msg; }
                        }
                        if engaged_button(ui, "Album check", false).clicked() {
                            let dir = crate::presets::user_preset_dir();
                            let msg = dir.parent()
                                .map(|p| p.join("album-tracks.txt"))
                                .and_then(|p| std::fs::read_to_string(p).ok())
                                .map(|t| {
                                    let vals: Vec<f32> = t.lines()
                                        .filter_map(|l| l.split("integrated=")
                                            .nth(1)?.split_whitespace().next()?
                                            .parse().ok()).collect();
                                    if vals.len() < 2 {
                                        format!("Album check: {} track(s) saved — save at least 2.", vals.len())
                                    } else {
                                        let max = vals.iter().cloned()
                                            .fold(f32::MIN, f32::max);
                                        let min = vals.iter().cloned()
                                            .fold(f32::MAX, f32::min);
                                        format!("Album check: {} tracks, loudness spread {:.1} LU ({:.1} to {:.1}){}.",
                                            vals.len(), max - min, min, max,
                                            if max - min <= 1.0 { " — consistent" }
                                            else { " — consider evening out" })
                                    }
                                })
                                .unwrap_or_else(|| "Album check: no tracks saved yet.".into());
                            diag::log_line(format!(
                                "action result: Album check: {msg}"));
                            if let Ok(mut sh) = shared.lock() { sh.status = msg; }
                        }
                    });
                    ui.add_space(8.0);
                    if !status.is_empty() {
                        ui.label(egui::RichText::new(&status)
                            .color(steel()).size(11.0));
                        ui.add_space(4.0);
                    }
                    ui.label(egui::RichText::new(
                        "Knobs: drag vertically · Shift for fine · double-click resets")
                        .color(MUTED).size(9.5));
                });
            });
            let interacting = ctx.input(|i| {
                i.pointer.is_decidedly_dragging()
                    || i.pointer.any_pressed()
                    || !i.events.is_empty()
            });
            let shot_active = ctx.data(|d| d.get_temp::<u8>(
                egui::Id::new("mr_shot_stage"))).unwrap_or(0) > 0;
            ctx.request_repaint_after(std::time::Duration::from_millis(
                repaint_ms(
                    updater::audio_active(live_input_peak_db, momentary),
                    update_busy || shot_active,
                    interacting)));
        },
    )
}

#[cfg(test)]
mod title_font_tests {
    use super::*;

    /// Regression: seventh patch crashed standalone + VST3 on open.
    /// set_fonts activates next pass; using the Orbitron family in
    /// the registration frame panicked in epaint. First pass must
    /// fall back, second pass must use Orbitron, neither may panic.
    #[test]
    fn title_font_first_frame_does_not_panic() {
        let ctx = egui::Context::default();
        let mut families = Vec::new();
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                register_title_font(ctx);
                let id = title_font_id(ctx);
                families.push(format!("{:?}", id.family));
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.label(egui::RichText::new("MASTERING REALITY").font(id));
                });
            });
        }
        assert_eq!(families[0], "Proportional");
        assert!(families[1].contains("orbitron"), "got {}", families[1]);
    }


    /// Regression: Reality Shift Mode toggle showed two tofu
    /// squares (engaged_button prepended a filled-circle glyph and
    /// the label carried another; neither exists in the embedded
    /// font). No UI string may use glyphs outside the font.
    #[test]
    fn no_tofu_glyphs_in_ui_strings() {
        let src = include_str!("editor.rs").split("#[cfg(test)]").next().unwrap();
        for g in ['\u{25cf}', '\u{25cb}', '\u{25c0}', '\u{25b6}',
                  '\u{2715}', '\u{26a0}'] {
            // Skip this test's own escape list.
            let hits = src.matches(g).count();
            assert_eq!(hits, 0, "tofu glyph U+{:04X} in editor.rs", g as u32);
        }
        let esc = format!("\\u{{{:x}}}", 0x25cf);
        assert_eq!(src.matches(&esc).count(), 0, "escaped tofu glyph");
    }

    /// String audit (Shawn screenshot): "Interstellar Auto" leaked
    /// into normal mode hint/progress. Name selection per mode.
    #[test]
    fn auto_name_per_mode() {
        assert_eq!(auto_name_for(true), "Interstellar Auto");
        assert_eq!(auto_name_for(false), "Full Auto");
        assert!(!manual_text("Flip Interstellar Auto on", false)
            .contains("Interstellar"));
        assert!(manual_text("Flip Interstellar Auto on", true)
            .contains("Interstellar Auto"));
    }

    /// Normal mode is the fresh-install default (Shawn), but a
    /// saved Reality Shift Mode preference still wins.
    #[test]
    fn reality_shift_mode_default_off_saved_preference_respected() {
        assert!(!parse_rs_mode_pref(None));
        assert!(!parse_rs_mode_pref(Some("off")));
        assert!(parse_rs_mode_pref(Some("on")));
        assert!(parse_rs_mode_pref(Some(" ON\n")));
        assert!(!parse_rs_mode_pref(Some("")));
    }

    /// Regression (Shawn: screenshot button crashes the app):
    /// egui Context is one RwLock; data_mut/input both take the
    /// write lock, so ctx.input() inside a data_mut closure
    /// deadlocks the editor thread. No ctx.* call may nest
    /// inside a data/data_mut/input closure.
    #[test]
    fn no_nested_ctx_calls_in_lock_closures() {
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        for (i, line) in src.lines().enumerate() {
            if line.contains("ctx.input") && line.contains("insert_temp") {
                panic!("nested ctx.input in insert_temp at line {}", i + 1);
            }
        }
        // Headless: the fixed pattern (read time, then store)
        // completes; the old nested pattern hangs forever.
        let ctx = egui::Context::default();
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("mr_shot_at"), now));
        assert!(ctx.data(|d| d.get_temp::<f64>(egui::Id::new("mr_shot_at"))).is_some());
    }

    /// Regression (Shawn: white spots in normal mode): normal
    /// mode paints only the opaque charcoal background — zero
    /// stars/nebula shapes. Reality Shift Mode paints many.
    #[test]
    fn normal_mode_has_no_stars() {
        for (space, expect_many) in [(false, false), (true, true)] {
            let ctx = egui::Context::default();
            let out = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0), egui::vec2(1380.0, 900.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    starfield(ui, space);
                });
            });
            let shapes = out.shapes.len();
            if expect_many {
                assert!(shapes > 100, "RS mode shapes: {shapes}");
            } else {
                assert!(shapes <= 2, "normal mode shapes: {shapes}");
            }
        }
    }


    /// Regression (Shawn: all three screenshot files showed the
    /// Advisor): stage views are distinct and a stage cannot
    /// capture before its overlay has repainted (time + frames).
    #[test]
    fn screenshot_stage_sequence() {
        assert_eq!(shot_stage_view(1),
            Some(("mastering-reality.png", false, false)));
        assert_eq!(shot_stage_view(2),
            Some(("mastering-reality-advisor.png", true, false)));
        assert_eq!(shot_stage_view(3),
            Some(("mastering-reality-manual.png", false, true)));
        assert_eq!(shot_stage_view(0), None);
        assert_eq!(shot_stage_view(4), None);
        // Not settled: too soon, or repaint hasn't happened.
        assert!(!shot_ready(0.10, 10));
        assert!(!shot_ready(1.00, 0));
        assert!(!shot_ready(1.00, 2));
        assert!(shot_ready(0.45, 3));
        assert!(shot_ready(2.00, 30));
        // Capture must be synchronous in the editor, never the
        // old thread-spawned named capture that raced overlays.
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        assert!(src.contains("capture_foreground_rgba()"));
        assert!(!src.contains("capture_window_to_downloads_named"));
        // Capture must read the composited screen, not the GL
        // window DC (stale frame -> identical files, Shawn).
        let upd = include_str!("updater.rs");
        assert!(upd.contains("GetDC(std::ptr::null_mut())"));
        assert!(!upd.contains("let win_dc = GetWindowDC"));
        // No full-height separator beside Amount (clipped
        // caption letter-tops = white spots, Shawn).
        assert!(!src.contains("eq_amount, \"Amount\", 50.0);\n                        ui.separator()"));
    }

    /// Auto-update is standalone-only and automatic by
    /// default: opening + periodic check, no-press install,
    /// staging while audio plays, snapshot restore, and the
    /// manual Update now / Dismiss / Manual / Check /
    /// Reinstall buttons all remain. Every updater entry
    /// point refuses to run in the VST3 (which never sets
    /// MASTERING_REALITY_STANDALONE=1).
    #[test]
    fn auto_update_standalone_only_with_dismiss_and_manual() {
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        for needle in ["check_for_update(VERSION)", "\"Update now\"",
                       "\"Dismiss\"", "\"Manual\"",
                       "\"Check for updates\"",
                       "\"Reinstall / patch\"",
                       "update_check_started",
                       "UPDATE_CHECK_INTERVAL",
                       "auto_apply_update",
                       "defer_reasons",
                       "record_check",
                       "changelog_note",
                       "clear_first_launch_marker",
                       "write_update_snapshot",
                       "take_update_snapshot"] {
            assert!(src.contains(needle), "editor missing {needle}");
        }
        let upd = include_str!("updater.rs");
        for needle in ["standalone_from", "require_standalone()?",
                       "name|size|updated_at|digest",
                       "verify_installer_bytes", "spawn_update_helper",
                       "process::exit"] {
            // process::exit lives in the editor, not the updater.
            if needle == "process::exit" {
                assert!(src.contains(needle));
            } else {
                assert!(upd.contains(needle), "updater missing {needle}");
            }
        }
        let lib = include_str!("lib.rs");
        assert!(lib.contains("updater::is_standalone()"));
        assert!(!lib.contains(
            "MASTERING_REALITY_STANDALONE\").is_ok()"));
    }

    #[test]
    fn updater_buttons_lock_until_terminal() {
        // Idle / held / failed (terminal): everything pressable.
        assert_eq!(updater_locks(false, false), (false, false));
        // Checking/downloading/installing: all locked.
        assert_eq!(updater_locks(true, false), (true, true));
        assert_eq!(updater_locks(true, true), (true, true));
        // Staged/deferred is not terminal: Check/Reinstall
        // stay locked, Update now remains the force path.
        assert_eq!(updater_locks(false, true), (true, false));
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        assert!(src.contains("ui.add_enabled(!locked, button)"));
        assert!(src.contains("try_lock_updater(&shared"));
        assert!(src.contains("ui.spinner()"));
    }

    #[test]
    fn nav_screen_and_button_label_logging() {
        assert_eq!(overlay_screen(false, false), ("main", false));
        assert_eq!(overlay_screen(true, false), ("advisor", false));
        assert_eq!(overlay_screen(false, true), ("manual", false));
        assert_eq!(overlay_screen(true, true),
            ("advisor+manual", true));
        assert_eq!(button_log_label("  Check for updates  "),
            "Check for updates");
        assert_eq!(button_log_label("a\nb\tc"), "a b c");
        let long = button_log_label(&"x".repeat(60));
        assert_eq!(long.chars().count(), 43);
        assert!(long.ends_with("..."));
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        assert!(src.contains("nav enter:"));
        assert!(src.contains("WARNING: nav mismatch"));
        assert!(src.contains("button hit:"));
    }

    #[test]
    fn idle_repaint_slows_only_when_static() {
        assert_eq!(repaint_ms(true, false, false), 33);
        assert_eq!(repaint_ms(false, true, false), 33);
        assert_eq!(repaint_ms(false, false, true), 33);
        assert_eq!(repaint_ms(false, false, false), 250);
    }

    #[test]
    fn advisor_settings_parse_and_clamp() {
        let ans = "Try this.\n```settings\neq3=99\nbus_thr=-14\nclip_drive=-2\nbogus=1\nroom_gain=-15\n```\nDone";
        let got = parse_advisor_settings(ans);
        assert_eq!(got, vec![("eq3".to_string(), 6.0),
                             ("bus_thr".to_string(), -14.0),
                             ("clip_drive".to_string(), 0.0)]);
        assert!(parse_advisor_settings("no block eq3=1").is_empty());
    }

    #[test]
    fn advisor_proposals_plain_hidden_unchanged_collapsed() {
        // Plain knob names, never raw ids (Shawn).
        assert_eq!(advisor_plain_name("hpf_freq", false),
                   "Front End Low cut");
        assert_eq!(advisor_plain_name("mb1_thr", false),
                   "Multiband Low Threshold");
        assert_eq!(advisor_plain_name("bus_attack", false),
                   "Glue Attack");
        assert_eq!(advisor_plain_name("eq1", false),
                   "EQ band 1 (60 Hz) gain");
        assert_eq!(advisor_plain_name("clip_drive", true),
                   "Pineapple Drive");
        assert_eq!(advisor_plain_name("clip_drive", false),
                   "Soft Clip Drive");
        assert_eq!(advisor_format_value("hpf_freq", 60.0), "60 Hz");
        assert_eq!(advisor_format_value("bus_ratio", 2.0), "2.0:1");
        // Settings block collapsed out of the displayed answer.
        let ans = "Tighten the low end.\n```settings\nhpf_freq=60\neq1=-3\n```\nThat should help.";
        let disp = advisor_display_text(ans);
        assert!(disp.contains("Tighten the low end."));
        assert!(disp.contains("That should help."));
        assert!(!disp.contains("hpf_freq"));
        assert!(!disp.contains("settings"));
        // Unchanged proposals hidden (30 -> 30, Shawn).
        let props = vec![("hpf_freq".to_string(), 30.0),
                         ("eq1".to_string(), -3.0)];
        let vis = advisor_visible_proposals(&props, |id| match id {
            "hpf_freq" => Some(30.0),
            "eq1" => Some(0.0),
            _ => None,
        });
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0].0, "eq1");
    }

    /// String audit, enforced (Shawn screenshot: "Interstellar
    /// Auto learning 99%" in normal mode): no UI string may
    /// hardcode Interstellar Auto. Allowed: comments, the
    /// auto_name_for/manual_text definitions, MANUAL bodies
    /// (rewritten by manual_text), and the hero switch label
    /// inside the Reality Shift Mode branch. Everything else
    /// must go through auto_name().
    #[test]
    fn no_hardcoded_interstellar_in_ui_strings() {
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        for (i, line) in src.lines().enumerate() {
            if !line.contains("Interstellar") { continue; }
            let t = line.trim_start();
            let in_comment = line.find("//")
                .map(|c| line[c..].contains("Interstellar"))
                .unwrap_or(false);
            let allowed = t.starts_with("//") || in_comment
                || t.starts_with("(\"")
                || line.contains("auto_name_for")
                || line.contains("if rs_mode { \"Interstellar Auto\" }")
                || line.contains("replace(\"Interstellar Auto\"")
                || line.contains("\"INTERSTELLAR AUTO\"");
            assert!(allowed,
                "hardcoded Interstellar at editor.rs:{}: {}",
                i + 1, t.chars().take(120).collect::<String>());
        }
    }

    /// Text fields must accept typed input once focused (advisor
    /// question, preset name). Simulates egui text events into a
    /// focused TextEdit exactly as the advisor field is built.
    /// (The Windows delivery side is egui-baseview's
    /// windows_keyboard_workaround, enabled in Cargo.toml: the
    /// parented plugin/standalone window otherwise never gets
    /// keyboard focus — egui-baseview issue #20.)
    #[test]
    fn text_edit_accepts_typed_input_when_focused() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        // Pass 1: render + request focus (advisor-open behavior).
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = ui.add_sized([900.0, 60.0],
                    egui::TextEdit::multiline(&mut text)
                        .id_salt("mr_advisor_question_field"));
                resp.request_focus();
            });
        });
        // Pass 2: typed text event arrives.
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Text("why boomy?".to_owned()));
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add_sized([900.0, 60.0],
                    egui::TextEdit::multiline(&mut text)
                        .id_salt("mr_advisor_question_field"));
            });
        });
        assert_eq!(text, "why boomy?");
    }

    /// Regression (Shawn screenshot): advisor question typed as
    /// "Couldsoundabitbrighteronthehighend" — DAW transport
    /// interception ate every space. A Key::Space press with no
    /// accompanying Text(" ") must still insert one space into
    /// the focused field, and a normal space (Key + Text) must
    /// not double-insert.
    #[test]
    fn space_key_rescued_into_focused_text_field() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let run = |ctx: &egui::Context, text: &mut String,
                   events: Vec<egui::Event>| {
            let mut input = egui::RawInput::default();
            input.events = events;
            let _ = ctx.run(input, |ctx| {
                rescue_space_key(ctx);
                egui::CentralPanel::default().show(ctx, |ui| {
                    let resp = ui.add_sized([900.0, 60.0],
                        egui::TextEdit::multiline(text)
                            .id_salt("mr_advisor_question_field"));
                    resp.request_focus();
                });
            });
        };
        run(&ctx, &mut text, vec![]);
        // Letters arrive normally.
        run(&ctx, &mut text,
            vec![egui::Event::Text("Could".to_owned())]);
        // Space: host delivered the key press, ate the character.
        run(&ctx, &mut text, vec![egui::Event::Key {
            key: egui::Key::Space, physical_key: None,
            pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE }]);
        run(&ctx, &mut text,
            vec![egui::Event::Text("sound".to_owned())]);
        assert_eq!(text, "Could sound");
        // Normal space (Key + Text together): exactly one space.
        run(&ctx, &mut text, vec![
            egui::Event::Key { key: egui::Key::Space,
                physical_key: None, pressed: true, repeat: false,
                modifiers: egui::Modifiers::NONE },
            egui::Event::Text(" ".to_owned())]);
        run(&ctx, &mut text,
            vec![egui::Event::Text("brighter".to_owned())]);
        assert_eq!(text, "Could sound brighter");
    }

    /// Diagnostics logging: toggle (default on) + Copy log in
    /// the Manual panel for standalone and VST3, rotating file
    /// next to the user presets, and the audio thread only ever
    /// pushes fixed-size ring events (no IO/locking/allocation).
    #[test]
    fn diagnostics_logging_toggle_copy_and_audio_ring() {
        let src = include_str!("editor.rs").split("#[cfg(test)]")
            .next().unwrap();
        for needle in ["Diagnostics logging: ON", "\"Copy log\"", "\"Send log\"",
                       "\"Export log to Downloads\"",
                       "diag::export_to_downloads",
                       "diag::set_enabled", "diag::copy_log",
                       "diag::flush()"] {
            assert!(src.contains(needle), "editor missing {needle}");
        }
        let lib = include_str!("lib.rs");
        // process() may only ring-push; file/queue logging there
        // would put IO or locking on the audio thread.
        let process = lib.split("fn process(").nth(1).unwrap()
            .split("impl ClapPlugin").next().unwrap();
        assert!(process.contains("diag::audio_event"));
        for banned in ["diag::log_line", "diag::error", "diag::flush",
                       "std::fs"] {
            assert!(!process.contains(banned),
                    "audio thread must not call {banned}");
        }
        let diag = include_str!("diag.rs");
        assert!(diag.contains("MAX_LOG_BYTES: u64 = 1024 * 1024"));
        assert!(crate::diag::parse_pref(None), "logging defaults on");
    }

    /// Regression (Shawn screenshot): persisted advisor model
    /// "llama3.1" (old default, never installed) 404'd on Ask.
    /// Saved-but-not-installed models migrate to an installed
    /// one; installed saved choices are kept.
    #[test]
    fn advisor_model_migrates_to_installed() {
        let installed = vec!["qwen2.5:3b".to_string(),
                             "llama3.2:latest".to_string()];
        assert_eq!(pick_advisor_model("llama3.1", &installed),
                   "qwen2.5:3b");
        assert_eq!(pick_advisor_model("llama3.2:latest", &installed),
                   "llama3.2:latest");
        assert_eq!(pick_advisor_model("gone:7b",
                       &["mistral:latest".to_string()]),
                   "mistral:latest");
        // Before /api/tags answers, stale default is not trusted.
        assert_eq!(pick_advisor_model("llama3.1", &[]), "qwen2.5:3b");
        assert_eq!(pick_advisor_model("custom:1b", &[]), "custom:1b");
    }
    /// Knob feel regression (Leveling Reality 2026-12-25,
    /// Mastering Reality 2026-12-27): slow drags accumulate in
    /// the raw position even though the displayed/set value
    /// snaps to a detent; scroll steps detents / fine steps.
    #[test]
    fn knob_raw_accumulates_past_detent_snap() {
        let param = FloatParam::new("Target LUFS", -14.0,
            FloatRange::Linear { min: -23.0, max: -6.0 });
        let detents = [-19.0, -16.0, -15.0, -14.0, -11.0, -9.0];
        // Raw is knob space: 0..1 across the detent range
        // -19..-9 (full sweep), not the -23..-6 parameter
        // range. Start at -14 detent (space 0.5), drag up
        // 1px/frame x30 (slow).
        let mut raw = knob_space_from_param(
            &param, param.preview_normalized(-14.0), Some(&detents));
        assert!((raw - 0.5).abs() < 1e-6);
        for _ in 0..30 { raw = knob_raw_after_drag(raw, -1.0, false); }
        // Raw moved 30*0.004=0.12 of the 10 dB detent range
        // = +1.2 dB, to -12.8 plain...
        assert!((detent_plain(raw, &detents) - (-12.8)).abs() < 0.05,
            "raw plain {}", detent_plain(raw, &detents));
        // ...so display snaps to -14 still (nearest), but
        // raw kept accumulating: 20 more frames crosses to
        // -11. The old code restarted each frame from the
        // snapped value and a 1px/frame drag never moved.
        for _ in 0..20 { raw = knob_raw_after_drag(raw, -1.0, false); }
        let set = knob_param_norm(&param, raw, Some(&detents));
        assert!((param.preview_plain(set) - (-11.0)).abs() < 0.01);
        // Fine drag is 5x slower; clamps at ends.
        assert!((knob_raw_after_drag(0.5, -10.0, true) - 0.508).abs() < 1e-6);
        assert_eq!(knob_raw_after_drag(0.999, -100.0, false), 1.0);
        assert_eq!(knob_raw_after_drag(0.001, 100.0, false), 0.0);
        // Scroll: detent knob jumps detent to detent, clamped.
        let at14 = knob_space_from_param(
            &param, param.preview_normalized(-14.0), Some(&detents));
        let up = knob_scroll_raw(&param, at14, 1.0, false, Some(&detents));
        assert!((detent_plain(up, &detents) - (-11.0)).abs() < 0.01);
        let down = knob_scroll_raw(&param, at14, -1.0, false, Some(&detents));
        assert!((detent_plain(down, &detents) - (-15.0)).abs() < 0.01);
        assert_eq!(knob_scroll_raw(&param, 1.0, 1.0, false,
                                    Some(&detents)), 1.0);
        assert_eq!(knob_scroll_raw(&param, 0.0, -1.0, false,
                                    Some(&detents)), 0.0);
        // Plain knob scroll: 1/50 range, Shift 1/200.
        assert!((knob_scroll_raw(&param, 0.5, 1.0, false, None) - 0.52).abs() < 1e-6);
        assert!((knob_scroll_raw(&param, 0.5, -1.0, true, None) - 0.495).abs() < 1e-6);
    }

    /// Regression (Shawn screenshots 2026-12-27): Target at
    /// -19 sat at ~10 o'clock and -9 at ~3 o'clock because
    /// the arc mapped the -23..-6 parameter range while
    /// detents only span -19..-9. Detent extremes must sit
    /// exactly on the sweep ends (0 and 1 in knob space =
    /// bottom-left / bottom-right), with no dead travel:
    /// dragging to either end sets the extreme detent, and
    /// every detent's arc position matches its tick.
    #[test]
    fn detent_extremes_fill_full_sweep() {
        let param = FloatParam::new("Target LUFS", -14.0,
            FloatRange::Linear { min: -23.0, max: -6.0 });
        let detents = [-19.0, -16.0, -15.0, -14.0, -11.0, -9.0];
        for (plain, space) in [(-19.0, 0.0), (-16.0, 0.3),
                               (-15.0, 0.4), (-14.0, 0.5),
                               (-11.0, 0.8), (-9.0, 1.0)] {
            let s = knob_space_from_param(
                &param, param.preview_normalized(plain),
                Some(&detents));
            assert!((s - space).abs() < 1e-6,
                "{plain} -> space {s}, want {space}");
            // Arc position for that raw equals the tick.
            assert!((knob_display_norm(&param, s, Some(&detents))
                     - space).abs() < 1e-6);
            // And setting from that position round-trips.
            let set = knob_param_norm(&param, s, Some(&detents));
            assert!((param.preview_plain(set) - plain).abs() < 0.01);
        }
        // Full drag travel is live: ends set extreme detents,
        // nothing beyond them to travel through.
        assert!((param.preview_plain(
            knob_param_norm(&param, 0.0, Some(&detents))) + 19.0)
            .abs() < 0.01);
        assert!((param.preview_plain(
            knob_param_norm(&param, 1.0, Some(&detents))) + 9.0)
            .abs() < 0.01);
        // Out-of-detent-range parameter values (host
        // automation) clamp to the sweep ends, not past.
        assert_eq!(knob_space_from_param(
            &param, param.preview_normalized(-23.0),
            Some(&detents)), 0.0);
        assert_eq!(knob_space_from_param(
            &param, param.preview_normalized(-6.0),
            Some(&detents)), 1.0);
        // Plain knobs unchanged: space = normalized value.
        assert_eq!(knob_space_from_param(&param, 0.25, None), 0.25);
        assert_eq!(knob_display_norm(&param, 0.25, None), 0.25);
    }
}
