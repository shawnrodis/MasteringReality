//! Space-themed egui editor, v0.2.2 runtime-scaled layout (2K/4K patched) (no scrolling): custom rotary knobs,
//! vertical EQ faders, meter bridge, designed two-column layout.
//! Deep-space dark, starfield, nebula purple/violet accents.

use crate::analysis::{load_reference, suggest_comp, suggest_comp_ref, suggest_eq, BandStats, EQ_BANDS, EQ_FREQS};
use crate::layout;
use crate::{updater, MasteringParams, Shared, VERSION};
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui};
use std::sync::{Arc, Mutex};

// Hardware-console palette: deep-space-tinted charcoal/graphite, ONE
// clear ion-blue accent (Shawn, 2026-12-16: blue, "not quite purple",
// a bit more space touch — distinctly blue, no violet/AI-purple).
const SPACE_BG: egui::Color32 = egui::Color32::from_rgb(11, 16, 26);
const PANEL_TOP: egui::Color32 = egui::Color32::from_rgb(27, 34, 48);
const PANEL_BOT: egui::Color32 = egui::Color32::from_rgb(17, 22, 33);
const NEBULA: egui::Color32 = egui::Color32::from_rgb(64, 156, 255); // ion blue accent
const VIOLET: egui::Color32 = egui::Color32::from_rgb(140, 200, 255); // light ion blue
const STAR: egui::Color32 = egui::Color32::from_rgb(232, 233, 235);
const MUTED: egui::Color32 = egui::Color32::from_rgb(150, 154, 160);
const CYAN: egui::Color32 = egui::Color32::from_rgb(130, 165, 185); // muted steel
const PINK: egui::Color32 = egui::Color32::from_rgb(205, 95, 80); // muted red
const TRACK: egui::Color32 = egui::Color32::from_rgb(44, 54, 72);

fn starfield(ui: &egui::Ui) {
    let rect = ui.ctx().screen_rect();
    let painter = ui.ctx().layer_painter(egui::LayerId::background());
    painter.rect_filled(rect, 0.0, SPACE_BG);
    let mut seed = 0x2545F491u32;
    for _ in 0..260 {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let x = rect.left() + (seed % 10000) as f32 / 10000.0 * rect.width();
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let y = rect.top() + (seed % 10000) as f32 / 10000.0 * rect.height();
        let r = 0.5 + (seed % 10) as f32 / 9.0;
        painter.circle_filled(egui::pos2(x, y), r, STAR.gamma_multiply(0.34));
    }
    // Space touch: present but restrained starfield, no nebula glows.
}

/// Panel with a subtle vertical gradient, thin nebula border, and a
/// small-caps style header with an accent tick.
fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::none()
        .stroke(egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.4)))
        .rounding(12.0)
        .inner_margin(egui::Margin { left: 14, right: 14, top: 10, bottom: 12 });
    let response = frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            let (tick, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
            ui.painter().rect_filled(tick, 1.5, NEBULA);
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
        egui::Stroke::new(1.0, VIOLET.gamma_multiply(0.35)));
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
            .stroke(egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.4)))
            .rounding(12.0)
            .inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 10 });
        frame.show(ui, |ui| {
            ui.set_min_size(egui::vec2(rect.width() - 24.0, rect.height() - 18.0));
            ui.set_max_size(egui::vec2(rect.width() - 24.0, rect.height() - 18.0));
            ui.horizontal(|ui| {
                let (tick, _) = ui.allocate_exact_size(egui::vec2(3.0, 14.0), egui::Sense::hover());
                ui.painter().rect_filled(tick, 1.5, NEBULA);
                ui.label(egui::RichText::new(title.to_uppercase())
                    .color(STAR).strong().size(12.0));
            });
            ui.add_space(4.0);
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

/// Rotary knob: drag vertically (Shift = fine), double-click resets.
/// Arc shows value, pointer line, label under, value readout under that.
fn knob(ui: &mut egui::Ui, setter: &ParamSetter, param: &FloatParam, label: &str, size: f32) {
    cell(ui, layout::knob_cell(size), size + 40.0, |ui| {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(size, size), egui::Sense::click_and_drag());
        let mut norm = param.modulated_normalized_value();
        if response.dragged() {
            let fine = ui.input(|i| i.modifiers.shift);
            let speed = if fine { 0.0008 } else { 0.004 };
            norm = (norm - response.drag_delta().y * speed).clamp(0.0, 1.0);
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, norm);
            setter.end_set_parameter(param);
        }
        if response.double_clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, param.default_normalized_value());
            setter.end_set_parameter(param);
            norm = param.default_normalized_value();
        }
        let center = rect.center();
        let radius = size * 0.5;
        let painter = ui.painter();
        // Outer glow ring + body with radial-ish shading (layered circles).
        painter.circle_filled(center, radius, egui::Color32::from_rgb(14, 15, 17));
        painter.circle_stroke(center, radius - 0.5,
            egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.55)));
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
        // Tick marks around the dial.
        for i in 0..=10 {
            let a = std::f32::consts::FRAC_PI_4 * 3.0
                + std::f32::consts::FRAC_PI_2 * 3.0 * i as f32 / 10.0;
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
                egui::Stroke::new(3.0, TRACK));
        }
        // Value arc (nebula -> cyan as it rises).
        let lit = (steps as f32 * norm) as usize;
        for i in 0..lit {
            let a0 = start + sweep * i as f32 / steps as f32;
            let a1 = start + sweep * (i + 1) as f32 / steps as f32;
            let color = NEBULA; // single-color arc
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
        painter.circle_filled(center, 2.5, VIOLET);
        ui.label(egui::RichText::new(label).color(MUTED).size(10.0));
        ui.label(egui::RichText::new(param.normalized_value_to_string(norm, true))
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
    let bg = if on { NEBULA } else { TRACK };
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

/// Vertical fader for an EQ band gain (bipolar, zero at center).
fn eq_fader(ui: &mut egui::Ui, setter: &ParamSetter, param: &FloatParam, freq_label: &str, width: f32, height: f32) {
    cell(ui, width, height + 40.0, |ui| {
        ui.label(egui::RichText::new(param.normalized_value_to_string(
            param.modulated_normalized_value(), false))
            .color(STAR).size(10.0).monospace());
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(26.0, height), egui::Sense::click_and_drag());
        let mut norm = param.modulated_normalized_value();
        if response.dragged() || response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                norm = (1.0 - (pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                setter.begin_set_parameter(param);
                setter.set_parameter_normalized(param, norm);
                setter.end_set_parameter(param);
            }
        }
        if response.double_clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, param.default_normalized_value());
            setter.end_set_parameter(param);
            norm = param.default_normalized_value();
        }
        let painter = ui.painter();
        let cx = rect.center().x;
        // Slot.
        let slot = egui::Rect::from_center_size(rect.center(), egui::vec2(6.0, rect.height()));
        painter.rect_filled(slot, 3.0, TRACK);
        // Fill from center to value.
        let center_y = rect.center().y;
        let value_y = rect.bottom() - norm * rect.height();
        let fill = egui::Rect::from_min_max(
            egui::pos2(cx - 3.0, value_y.min(center_y)),
            egui::pos2(cx + 3.0, value_y.max(center_y)));
        painter.rect_filled(fill, 3.0, if norm >= 0.5 { CYAN } else { PINK });
        // Zero line + ticks.
        painter.line_segment(
            [egui::pos2(rect.left(), center_y), egui::pos2(rect.right(), center_y)],
            egui::Stroke::new(1.0, MUTED.gamma_multiply(0.7)));
        for t in [0.0f32, 0.25, 0.75, 1.0] {
            let y = rect.bottom() - t * rect.height();
            painter.line_segment(
                [egui::pos2(cx - 8.0, y), egui::pos2(cx - 5.0, y)],
                egui::Stroke::new(1.0, MUTED.gamma_multiply(0.5)));
            painter.line_segment(
                [egui::pos2(cx + 5.0, y), egui::pos2(cx + 8.0, y)],
                egui::Stroke::new(1.0, MUTED.gamma_multiply(0.5)));
        }
        // Thumb.
        let thumb = egui::Rect::from_center_size(
            egui::pos2(cx, value_y), egui::vec2(24.0, 13.0));
        painter.rect_filled(thumb, 4.0, egui::Color32::from_rgb(58, 61, 66));
        painter.rect_stroke(thumb, 4.0, egui::Stroke::new(1.0, VIOLET), egui::StrokeKind::Inside);
        painter.line_segment(
            [egui::pos2(thumb.left() + 4.0, value_y), egui::pos2(thumb.right() - 4.0, value_y)],
            egui::Stroke::new(2.0, STAR));
        ui.label(egui::RichText::new(freq_label).color(MUTED).size(10.0));
    });
}

/// Horizontal meter bar with scale ticks.
fn meter(ui: &mut egui::Ui, label: &str, value: f32, min: f32, max: f32,
         text: String, width: f32) {
    ui.horizontal(|ui| {
        ui.add_sized([74.0, 14.0],
            egui::Label::new(egui::RichText::new(label).color(MUTED).size(10.5)));
        let frac = ((value - min) / (max - min)).clamp(0.0, 1.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 12.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, TRACK);
        let mut fill = rect;
        fill.set_width(rect.width() * frac);
        let color = if frac > 0.92 { PINK } else if frac > 0.75 { NEBULA } else { CYAN };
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
    painter.rect_filled(rect, 3.0, TRACK);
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

/// Reference vs your-track curve graph (log frequency, dB).
fn curve_graph(ui: &mut egui::Ui, input: &[f32; EQ_BANDS],
               reference: Option<&[f32; EQ_BANDS]>, auto: &[f32; EQ_BANDS], height: f32) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(20, 21, 24));
    painter.rect_stroke(rect, 8.0,
        egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.35)), egui::StrokeKind::Inside);
    let x_of = |f: f32| {
        let t = (f.ln() - 40f32.ln()) / (16000f32.ln() - 40f32.ln());
        rect.left() + 8.0 + t.clamp(0.0, 1.0) * (rect.width() - 16.0)
    };
    let y_of = |db: f32| {
        let t = ((db + 18.0) / 24.0).clamp(0.0, 1.0);
        rect.bottom() - 14.0 - t * (rect.height() - 28.0)
    };
    // Grid.
    for f in [50.0f32, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0] {
        let x = x_of(f);
        painter.line_segment([egui::pos2(x, rect.top() + 6.0),
                              egui::pos2(x, rect.bottom() - 14.0)],
            egui::Stroke::new(1.0, TRACK.gamma_multiply(0.55)));
        painter.text(egui::pos2(x, rect.bottom() - 7.0), egui::Align2::CENTER_CENTER,
            if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f:.0}") },
            egui::FontId::proportional(8.5), MUTED);
    }
    for db in [-12.0f32, -6.0, 0.0, 6.0] {
        let y = y_of(db);
        painter.line_segment([egui::pos2(rect.left() + 8.0, y),
                              egui::pos2(rect.right() - 8.0, y)],
            egui::Stroke::new(1.0, TRACK.gamma_multiply(0.55)));
    }
    let draw_curve = |curve: &[f32; EQ_BANDS], color: egui::Color32, fill: bool| {
        let pts: Vec<egui::Pos2> = (0..EQ_BANDS)
            .map(|i| egui::pos2(x_of(EQ_FREQS[i]), y_of(curve[i]))).collect();
        if fill {
            for w in pts.windows(2) {
                let quad = vec![w[0], w[1],
                    egui::pos2(w[1].x, rect.bottom() - 14.0),
                    egui::pos2(w[0].x, rect.bottom() - 14.0)];
                painter.add(egui::Shape::convex_polygon(
                    quad, color.gamma_multiply(0.13), egui::Stroke::NONE));
            }
        }
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], egui::Stroke::new(2.0, color));
        }
        for pt in &pts {
            painter.circle_filled(*pt, 3.0, color);
            painter.circle_stroke(*pt, 3.0, egui::Stroke::new(1.0, STAR));
        }
    };
    if let Some(r) = reference {
        draw_curve(r, CYAN, true);
    }
    draw_curve(input, VIOLET, true);
    // Auto correction as a dashed-ish pink overlay (offset from input).
    let corrected: [f32; EQ_BANDS] = std::array::from_fn(|i| input[i] + auto[i]);
    if auto.iter().any(|v| v.abs() > 0.05) {
        draw_curve(&corrected, PINK, false);
    }
    painter.text(egui::pos2(rect.left() + 12.0, rect.top() + 12.0),
        egui::Align2::LEFT_CENTER, "— Reference",
        egui::FontId::proportional(10.0), CYAN);
    painter.text(egui::pos2(rect.left() + 12.0, rect.top() + 26.0),
        egui::Align2::LEFT_CENTER, "— Your track",
        egui::FontId::proportional(10.0), VIOLET);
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
            cell(ui, 54.0, 92.0, |ui| {
                let frac = (-gr / 12.0).clamp(0.0, 1.0);
                let peak_frac = (-peaks[i] / 12.0).clamp(0.0, 1.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(16.0, 54.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 3.0, TRACK);
                let mut fill = rect;
                fill.set_top(rect.bottom() - rect.height() * frac);
                let color = if frac > 0.5 { PINK } else if frac > 0.2 { NEBULA } else { CYAN };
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
                  lp_on: bool, lp_freq: f32, lp_res: f32) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 74.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, egui::Color32::from_rgb(20, 21, 24));
    painter.rect_stroke(rect, 8.0,
        egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.35)), egui::StrokeKind::Inside);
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
            quad, NEBULA.gamma_multiply(0.16), egui::Stroke::NONE));
        painter.line_segment([w[0], w[1]], egui::Stroke::new(2.0, VIOLET));
    }
    painter.text(egui::pos2(rect.left() + 10.0, rect.bottom() - 10.0),
        egui::Align2::LEFT_CENTER, "20 Hz",
        egui::FontId::proportional(8.5), MUTED);
    painter.text(egui::pos2(rect.right() - 10.0, rect.bottom() - 10.0),
        egui::Align2::RIGHT_CENTER, "20 kHz",
        egui::FontId::proportional(8.5), MUTED);
}

const MANUAL: &[(&str, &str)] = &[
    ("The workflow", "1. Load a reference track (Load reference…).\n2. Play your song through once — the plugin analyzes its tonal curve and loudness live.\n3. Hit Auto Match EQ, then set Amount and fine-tune the band faders.\n4. Multiband + Glue: hit Auto suggest, then fine-tune the knobs. With a reference loaded, suggestions also move your dynamics toward the reference's. Watch the GR bars — a little movement is glue, constant deep GR is squashing.\n5. Add Soft Clip Drive for perceived loudness if needed.\n6. Hit Auto Loudness: gain is set to hit -14 LUFS integrated (Spotify / DistroKid) with the limiter ceiling at -1.0 dBTP.\n7. A/B against the reference (level-matched) to check your work."),
    ("Loudness bridge", "Integrated is the whole-song loudness Spotify measures; Short-term and Momentary are live. True peak must stay at or below the ceiling (-1.0 dBTP default). The GR strip shows every compressor: multiband Low / Low-mid / High-mid / High, Glue, and Limiter — bar, number, and peak-hold tick."),
    ("Reference Match", "Cyan curve is the reference, violet is your track, pink is your track after the auto correction. Faders are per-band fine-tuning on top of the auto dial. Amount scales how much of the correction applies."),
    ("Front End", "Low cut removes sub rumble (30 Hz default). Low-pass is your GLow replacement — Gain / Cut Off / Resonance, wide open by default. The curve shows the combined response live."),
    ("Multiband + Glue + Soft Clip", "Multiband compresses four bands separately; Glue is the bus compressor for cohesion; Soft Clip shaves transients smoothly for loudness without hard clipping. Auto suggest gets you close; knobs are yours after."),
    ("Room Corrector", "One button. Corrects your room (120 Hz notch) while you mix and master — monitor only. It auto-bypasses during offline render, so it never prints into your bounce."),
    ("Standalone app", "Screenshot saves the window to Downloads. Check for updates / Reinstall / patch keep the app and plugin current (never downgrades)."),
    ("Presets vs reference", "Preset = starting point; reference = target. Loading a reference changes nothing by itself. Auto Match overrides the preset's EQ band gains (Amount blends how much). Auto Suggest nudges compressor settings from wherever the preset put them. Nothing changes unless you press those buttons."),
    ("Advisor (optional) — how to use", "Off by default and fully optional: no polling, no startup cost, nothing happens until you press Advisor in the header and then Ask advisor. It needs Ollama running locally (localhost:11434 — same setup as File Namer AI); if it isn't reachable, the panel just says so and everything else works. Type a question (or leave it blank for a general read), pick the model name in the Model box (remembered between sessions), and press Ask advisor. It reads the measurements — curve difference vs reference, compressor gain reduction, LUFS/true peak, current settings, preset — and suggests concrete tweaks in plain language. Limits: it cannot hear your audio, only the numbers; it never changes settings itself, you turn the knobs; answers take as long as your local model takes."),
    ("Presets", "Header selector: ◀ ▶ steps through presets, the dropdown groups them by genre (Metal, Deathcore, Rock, Pop, Hip-Hop, EDM, Country, Jazz, Classical, Acoustic, R&B, Punk, Indie, Cinematic, Podcast, plus Default/Flat and Spotify Ready). Save preset… stores every parameter (room corrector included) as a file in Documents/Mastering Reality/Presets; Delete removes a user preset. Works in the VST3 and standalone."),
    ("Knobs", "Drag vertically. Shift = fine adjustment. Double-click resets."),
];

fn action_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(
        egui::RichText::new(text).color(STAR).size(11.5))
        .fill(egui::Color32::from_rgb(34, 42, 56))
        .stroke(egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.6)))
        .rounding(8.0))
}

/// Action button with an OBVIOUS engaged state: blue fill + dark
/// text + dot when active, plain dark when idle (Shawn, 2026-12-16:
/// "make it more obvious when the auto loudness and reset meters
/// are engaged").
fn engaged_button(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    if active {
        ui.add(egui::Button::new(
            egui::RichText::new(format!("\u{25cf} {text}"))
                .color(egui::Color32::from_rgb(8, 16, 28)).strong().size(11.5))
            .fill(NEBULA)
            .stroke(egui::Stroke::new(1.5, VIOLET))
            .rounding(8.0))
    } else {
        action_button(ui, text)
    }
}

/// Momentary engaged flash (Reset meters / Auto match / Auto suggest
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
        ("eq_amount", &params.eq_amount),
        ("eq1", &params.eq1), ("eq2", &params.eq2), ("eq3", &params.eq3), ("eq4", &params.eq4),
        ("eq5", &params.eq5), ("eq6", &params.eq6), ("eq7", &params.eq7), ("eq8", &params.eq8),
        ("mb1_thr", &params.mb1_thr), ("mb1_ratio", &params.mb1_ratio),
        ("mb2_thr", &params.mb2_thr), ("mb2_ratio", &params.mb2_ratio),
        ("mb3_thr", &params.mb3_thr), ("mb3_ratio", &params.mb3_ratio),
        ("mb4_thr", &params.mb4_thr), ("mb4_ratio", &params.mb4_ratio),
        ("bus_thr", &params.bus_thr), ("bus_ratio", &params.bus_ratio),
        ("bus_attack", &params.bus_attack), ("bus_release", &params.bus_release),
        ("clip_drive", &params.clip_drive), ("ceiling", &params.ceiling),
        ("target_lufs", &params.target_lufs), ("output_gain", &params.output_gain),
        ("room_freq", &params.room_freq), ("room_gain", &params.room_gain),
        ("room_q", &params.room_q),
    ]
}

fn bool_params(params: &MasteringParams) -> Vec<(&'static str, &BoolParam)> {
    vec![
        ("hpf_on", &params.hpf_on), ("lowpass_on", &params.lowpass_on),
        ("mb_on", &params.mb_on), ("bus_on", &params.bus_on),
        ("room_on", &params.room_on), ("ab_ref", &params.ab_ref),
    ]
}

fn apply_preset(setter: &ParamSetter, params: &MasteringParams, preset: &crate::presets::Preset) {
    // Reset to defaults first so unspecified values don't leak across.
    for (_, param) in float_params(params) {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    }
    for (id, param) in bool_params(params) {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, id != "ab_ref"); // defaults: all on except A/B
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
        if let Some(v) = preset.bools.get(id) {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, *v);
            setter.end_set_parameter(param);
        }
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

pub fn create(
    params: Arc<MasteringParams>,
    shared: Arc<Mutex<Shared>>,
) -> Option<Box<dyn Editor>> {
    let editor_state = params.editor_state.clone();
    {
        let standalone = shared.lock().map(|s| s.standalone).unwrap_or(false);
        if standalone {
            let shared2 = shared.clone();
            std::thread::spawn(move || {
                let msg = match updater::fetch_latest() {
                    Ok(info) if updater::is_newer(&info.version, VERSION) =>
                        format!("Version {} is available (you have {}).", info.version, VERSION),
                    Ok(_) => "You're up to date.".to_string(),
                    Err(_) => String::new(),
                };
                if let Ok(mut s) = shared2.lock() { s.update_status = msg; }
            });
        }
    }
    create_egui_editor(
        editor_state,
        (),
        |_, _| {},
        move |ctx, setter, _state| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = SPACE_BG;
            visuals.window_fill = PANEL_BOT;
            visuals.widgets.noninteractive.fg_stroke.color = STAR;
            visuals.selection.bg_fill = NEBULA;
            ctx.set_visuals(visuals);
            ctx.style_mut(|style| {
                style.spacing.item_spacing = egui::vec2(6.0, 4.0);
            });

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
                    Err(e) => format!("Screenshot failed: {e}"),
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
                 s.auto_eq, s.status.clone(), s.update_status.clone(), s.standalone)
            };
            let (momentary, short_term, integrated, true_peak, lim_gr, bus_gr,
                 mb_gr, input_curve, analyzed, reference, input_dyn, auto_eq, status,
                 update_status, standalone) = snap;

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
                starfield(ui);
                let full = ui.max_rect();
                let lay = layout::compute(full.width(), full.height());
                let rect = |r: layout::Rect| {
                    egui::Rect::from_min_size(
                        egui::pos2(full.left() + r.x, full.top() + r.y),
                        egui::vec2(r.w, r.h))
                };

                // ---- Header (36) ----
                ui.allocate_ui_at_rect(rect(lay.header), |ui| {
                    ui.horizontal_centered(|ui| {
                        // Small orbit mark — quiet space nod.
                        let (orbit, _) = ui.allocate_exact_size(
                            egui::vec2(34.0, 24.0), egui::Sense::hover());
                        {
                            let painter = ui.painter();
                            let c = orbit.center();
                            painter.circle_filled(c, 5.0, NEBULA);
                            for i in 0..28 {
                                let a = std::f32::consts::TAU * i as f32 / 28.0;
                                let pt = c + egui::vec2(a.cos() * 15.0, a.sin() * 6.0);
                                painter.circle_filled(pt, 1.0, MUTED.gamma_multiply(0.8));
                            }
                            painter.circle_filled(c + egui::vec2(15.0, 0.0), 2.0, STAR);
                        }
                        ui.label(egui::RichText::new("MASTERING REALITY")
                            .color(STAR).strong().size(21.0));
                        ui.label(egui::RichText::new(format!("v{VERSION}"))
                            .color(CYAN).size(12.0));
                        let advisor_id = egui::Id::new("mr_advisor_open");
                        let mut advisor_open = ctx.data(|d| d.get_temp::<bool>(advisor_id)).unwrap_or(false);
                        if engaged_button(ui, if advisor_open { "✕ Advisor" } else { "Advisor" }, advisor_open).clicked() {
                            advisor_open = !advisor_open;
                            ctx.data_mut(|d| d.insert_temp(advisor_id, advisor_open));
                        }
                        let manual_id = egui::Id::new("mr_manual_open");
                        let mut manual_open = ctx.data(|d| d.get_temp::<bool>(manual_id)).unwrap_or(false);
                        if engaged_button(ui, if manual_open { "✕ Manual" } else { "? Manual" }, manual_open).clicked() {
                            manual_open = !manual_open;
                            ctx.data_mut(|d| d.insert_temp(manual_id, manual_open));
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
                        if engaged_button(ui, "◀",
                                flash_active(ctx, "mr_preset_prev_flash", 0.8)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_prev_flash");
                            let next = (idx + all_presets.len() - 1) % all_presets.len();
                            apply_preset(setter, &params, &all_presets[next].clone());
                            current = all_presets[next].name.clone();
                        }
                        egui::ComboBox::from_id_salt("mr_preset_combo")
                            .width(300.0)
                            .selected_text(format!("{} — {}", all_presets[idx].genre, current))
                            .show_ui(ui, |ui| {
                                let mut last_genre = String::new();
                                for preset in all_presets.clone() {
                                    if preset.genre != last_genre {
                                        ui.label(egui::RichText::new(preset.genre.to_uppercase())
                                            .color(NEBULA).strong().size(10.0));
                                        last_genre = preset.genre.clone();
                                    }
                                    if ui.selectable_label(preset.name == current,
                                            &preset.name).clicked() {
                                        apply_preset(setter, &params, &preset);
                                        current = preset.name.clone();
                                    }
                                }
                            });
                        if engaged_button(ui, "▶",
                                flash_active(ctx, "mr_preset_next_flash", 0.8)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_next_flash");
                            let next = (idx + 1) % all_presets.len();
                            apply_preset(setter, &params, &all_presets[next].clone());
                            current = all_presets[next].name.clone();
                        }
                        if engaged_button(ui, "Save preset…",
                                flash_active(ctx, "mr_preset_save_flash", 2.0)
                                || ctx.data(|d| d.get_temp::<bool>(
                                    egui::Id::new("mr_preset_save_open"))).unwrap_or(false)).clicked() {
                            ctx.data_mut(|d| d.insert_temp(
                                egui::Id::new("mr_preset_save_open"), true));
                        }
                        let is_user = all_presets[idx].factory == false;
                        if ui.add_enabled(is_user,
                                egui::Button::new("Delete")).clicked() {
                            match crate::presets::delete_user_preset(&current) {
                                Ok(()) => {
                                    if let Ok(mut s) = shared.lock() {
                                        s.status = format!("Deleted preset '{current}'.");
                                    }
                                    all_presets.retain(|p| p.name != current);
                                    current = "Default / Flat".to_string();
                                }
                                Err(e) => {
                                    if let Ok(mut s) = shared.lock() {
                                        s.status = format!("Delete failed: {e}");
                                    }
                                }
                            }
                        }
                        ctx.data_mut(|d| {
                            d.insert_temp(presets_id, all_presets);
                            d.insert_temp(current_id, current);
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
                            ui.text_edit_singleline(&mut name);
                            ui.horizontal(|ui| {
                                if engaged_button(ui, "Save",
                                        flash_active(ctx, "mr_preset_save_flash", 2.0)).clicked()
                                        && !name.trim().is_empty() {
                                    mark_flash(ctx, "mr_preset_save_flash");
                                    let preset = capture_preset(&params, name.trim());
                                    let msg = match crate::presets::save_user_preset(&preset) {
                                        Ok(_) => format!("Saved preset '{}' to Documents/Mastering Reality/Presets.", preset.name),
                                        Err(e) => format!("Save failed: {e}"),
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
                        let model_id = egui::Id::new("mr_advisor_model");
                        let mut model = ctx.data(|d| d.get_temp::<String>(model_id))
                            .unwrap_or_else(|| {
                                std::fs::read_to_string(crate::presets::user_preset_dir()
                                    .parent().unwrap().join("advisor-model.txt"))
                                    .map(|t| t.trim().to_string())
                                    .unwrap_or_else(|_| "llama3.1".to_string())
                            });
                        let q_id = egui::Id::new("mr_advisor_question");
                        let mut question = ctx.data(|d| d.get_temp::<String>(q_id)).unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Model:").color(MUTED).size(11.0));
                            ui.add_sized([220.0, 22.0], egui::TextEdit::singleline(&mut model));
                            ui.label(egui::RichText::new(
                                "Local Ollama at localhost:11434. Advisor only advises — it never changes settings.")
                                .color(MUTED).size(11.0));
                        });
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new("Your question (or leave blank for a general read):")
                            .color(MUTED).size(11.0));
                        ui.add_sized([900.0, 60.0],
                            egui::TextEdit::multiline(&mut question).hint_text(
                                "e.g. Why does the low end feel boomy? What should I tweak first?"));
                        ui.add_space(6.0);
                        let (busy, answer) = {
                            let sh = shared.lock().unwrap();
                            (sh.advisor_busy, sh.advisor_answer.clone())
                        };
                        if ui.add_enabled(!busy, egui::Button::new(
                                egui::RichText::new(
                                    if busy { "\u{25cf} Asking…" } else { "Ask advisor" })
                                    .color(if busy {
                                        egui::Color32::from_rgb(8, 16, 28)
                                    } else { STAR }).strong())
                                .fill(if busy { NEBULA }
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
                                "You are a mastering advisor inside the Mastering Reality plugin.                                  Explain in plain language and suggest concrete tweaks. Do not claim you changed anything.\n                                 Preset: {preset_name}. Reference: {}.\n                                 Integrated {integrated:.1} LUFS (target {:.1}), true peak {true_peak:.1} dBTP,                                  limiter GR {lim_gr:.1} dB, glue GR {bus_gr:.1} dB, multiband GR {:?}.\n                                 Curve difference vs reference per band: {}.\n                                 Current settings: {}.\nQuestion: {}",
                                reference.as_ref().map(|(n, _, _, _, _)| n.as_str()).unwrap_or("none"),
                                params.target_lufs.value(), mb_gr,
                                curve_diff.join(", "), settings.join(", "),
                                if question.trim().is_empty() { "Give a general read of this master and the top tweaks." } else { question.trim() });
                            if let Ok(mut sh) = shared.lock() {
                                sh.advisor_busy = true;
                                sh.advisor_answer = "Asking local Ollama…".into();
                            }
                            let shared2 = shared.clone();
                            let model2 = model.clone();
                            std::thread::spawn(move || {
                                let answer = match ureq::post("http://localhost:11434/api/generate")
                                    .timeout(std::time::Duration::from_secs(120))
                                    .send_json(serde_json::json!({
                                        "model": model2, "prompt": prompt, "stream": false }))
                                {
                                    Ok(resp) => resp.into_json::<serde_json::Value>()
                                        .ok()
                                        .and_then(|v| v.get("response")
                                            .and_then(|r| r.as_str()).map(|t| t.to_string()))
                                        .unwrap_or_else(|| "Ollama replied without text.".into()),
                                    Err(_) => "Ollama not reachable at localhost:11434 — advisor is optional, everything else works.".into(),
                                };
                                if let Ok(mut sh) = shared2.lock() {
                                    sh.advisor_answer = answer;
                                    sh.advisor_busy = false;
                                }
                            });
                        }
                        ui.add_space(8.0);
                        egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
                            ui.label(egui::RichText::new(if answer.is_empty() {
                                    "Ask a question and the advisor will read the measurements and suggest tweaks."
                                } else { &answer })
                                .color(STAR).size(13.0));
                        });
                        ctx.data_mut(|d| {
                            d.insert_temp(model_id, model);
                            d.insert_temp(q_id, question);
                        });
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                    return;
                }

                if ctx.data(|d| d.get_temp::<bool>(egui::Id::new("mr_manual_open"))).unwrap_or(false) {
                    // Manual replaces the main area (no scrolling).
                    section_at(ui, rect(lay.manual),
                        "Manual — how to use Mastering Reality", |ui| {
                        ui.columns(2, |cols| {
                            for (i, (head, body)) in MANUAL.iter().enumerate() {
                                let ui = &mut cols[i % 2];
                                ui.label(egui::RichText::new(*head)
                                    .color(VIOLET).strong().size(13.0));
                                ui.label(egui::RichText::new(*body)
                                    .color(STAR).size(12.0));
                                ui.add_space(10.0);
                            }
                        });
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(33));
                    return;
                }

                // ---- Meter bridge (158) ----
                section_at(ui, rect(lay.bridge),
                    "Loudness — Spotify / DistroKid", |ui| {
                    ui.horizontal_top(|ui| {
                        cell(ui, 130.0, 104.0, |ui| {
                            ui.label(egui::RichText::new(
                                if integrated <= -70.0 { "—".to_string() }
                                else { format!("{integrated:.1}") })
                                .color(STAR).strong().size(40.0).monospace());
                            ui.label(egui::RichText::new("LUFS INTEGRATED")
                                .color(MUTED).size(10.0));
                            ui.label(egui::RichText::new(
                                if true_peak <= -69.0 { "True peak -- dBTP".to_string() }
                                else { format!("True peak {true_peak:.1} dBTP") })
                                .color(if true_peak > -1.0 { PINK } else { CYAN })
                                .size(11.0).monospace());
                        });
                        ui.separator();
                        ui.vertical(|ui| {
                            meter(ui, "Integrated", integrated, -40.0, -6.0,
                                  if integrated <= -69.0 { "-- LUFS".into() } else { format!("{integrated:.1} LUFS") }, 190.0);
                            meter(ui, "Short-term", short_term, -40.0, -6.0,
                                  if short_term <= -69.0 { "-- LUFS".into() } else { format!("{short_term:.1} LUFS") }, 190.0);
                            meter(ui, "Momentary", momentary, -40.0, -6.0,
                                  if momentary <= -69.0 { "-- LUFS".into() } else { format!("{momentary:.1} LUFS") }, 190.0);
                            meter(ui, "True peak", true_peak, -12.0, 0.0,
                                  if true_peak <= -69.0 { "-- dBTP".into() } else { format!("{true_peak:.1} dBTP") }, 190.0);
                            ui.horizontal(|ui| {
                                ui.add_sized([74.0, 14.0], egui::Label::new(
                                    egui::RichText::new("Limiter GR").color(MUTED).size(10.5)));
                                gr_meter(ui, lim_gr, 190.0);
                                ui.label(egui::RichText::new(format!("{lim_gr:.1} dB"))
                                    .color(STAR).size(10.5).monospace());
                            });
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            knob(ui, setter, &params.target_lufs, "Target", 56.0);
                            knob(ui, setter, &params.output_gain, "Output gain", 56.0);
                            knob(ui, setter, &params.ceiling, "Ceiling", 56.0);
                        });
                        ui.vertical(|ui| {
                            // Auto loudness stays visibly engaged while
                            // the gain it set (for the current target)
                            // is still in effect; touching Output gain
                            // or Target disengages it.
                            let auto_id = egui::Id::new("mr_auto_loudness");
                            let auto_state = ctx.data(|d|
                                d.get_temp::<(f32, f32)>(auto_id));
                            let auto_active = auto_state.map(|(gain, target)|
                                (params.output_gain.value() - gain).abs() < 0.051
                                && (params.target_lufs.value() - target).abs() < 0.051)
                                .unwrap_or(false);
                            if engaged_button(ui, "Auto loudness", auto_active).clicked() {
                                if integrated > -60.0 {
                                    let new_gain = (params.output_gain.value()
                                        + (params.target_lufs.value() - integrated))
                                        .clamp(-24.0, 24.0);
                                    setter.begin_set_parameter(&params.output_gain);
                                    setter.set_parameter(&params.output_gain, new_gain);
                                    setter.end_set_parameter(&params.output_gain);
                                    ctx.data_mut(|d| d.insert_temp(auto_id,
                                        (new_gain, params.target_lufs.value())));
                                    if let Ok(mut s) = shared.lock() {
                                        s.status = format!(
                                            "Auto loudness engaged: output gain {new_gain:+.1} dB for {:.0} LUFS target.",
                                            params.target_lufs.value());
                                    }
                                } else if let Ok(mut s) = shared.lock() {
                                    s.status = "Play your song through first so loudness can be measured.".into();
                                }
                            }
                            ui.add_space(6.0);
                            let reset_active = flash_active(ctx, "mr_reset_flash", 1.5);
                            if engaged_button(ui, "Reset meters", reset_active).clicked() {
                                if let Ok(mut s) = shared.lock() {
                                    s.reset_analysis = true;
                                    s.status = "Meters reset.".into();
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
                        });
                    });
                });

                // LEFT: reference match (full height)
                section_at(ui, rect(lay.left),
                    "01 · Reference Match", |ui| {
                    ui.horizontal(|ui| {
                        if engaged_button(ui, "Load reference…", reference.is_some()).clicked() {
                            let shared2 = shared.clone();
                            std::thread::spawn(move || {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Audio", &["mp3", "wav", "flac"])
                                    .pick_file()
                                {
                                    match load_reference(&path) {
                                        Ok(info) => {
                                            if let Ok(mut s) = shared2.lock() {
                                                s.status = format!(
                                                    "Reference loaded: {} ({:.1} LUFS). Play your song through, then Auto match.",
                                                    info.name, info.integrated_lufs);
                                                s.reference = Some(Arc::new(info));
                                            }
                                        }
                                        Err(e) => {
                                            if let Ok(mut s) = shared2.lock() {
                                                s.status = format!("Reference load failed: {e}");
                                            }
                                        }
                                    }
                                }
                            });
                        }
                        if engaged_button(ui, "Auto match EQ",
                                flash_active(ctx, "mr_match_flash", 2.0)).clicked() {
                            if let Some((_, ref_curve, _, _, _)) = &reference {
                                if analyzed {
                                    let suggestion = suggest_eq(&input_curve, ref_curve);
                                    if let Ok(mut s) = shared.lock() {
                                        s.auto_eq = suggestion;
                                        s.status = "Reference match applied over preset EQ (Amount blends it). Fine-tune per band below.".into();
                                    }
                                    mark_flash(ctx, "mr_match_flash");
                                } else if let Ok(mut s) = shared.lock() {
                                    s.status = "Play your song through once first so it can be analyzed.".into();
                                }
                            } else if let Ok(mut s) = shared.lock() {
                                s.status = "Load a reference track first.".into();
                            }
                        }
                        toggle(ui, setter, &params.ab_ref, "A/B (level-matched)");
                    });
                    if let Some((name, _ref_curve, ref_lufs, _, _)) = &reference {
                        ui.label(egui::RichText::new(format!(
                            "Reference: {name} · {ref_lufs:.1} LUFS"))
                            .color(CYAN).size(11.0));
                    } else {
                        ui.label(egui::RichText::new(
                            "Load a reference (e.g. a Datalysium track), play your song through, then Auto match.")
                            .color(MUTED).size(11.0));
                    }
                    ui.add_space(4.0);
                    curve_graph(ui, &input_curve,
                        reference.as_ref().map(|(_, c, _, _, _)| c), &auto_eq, layout::LEFT_GRAPH_H);
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        knob(ui, setter, &params.eq_amount, "Amount", 80.0);
                        ui.separator();
                        let eq_params = [&params.eq1, &params.eq2, &params.eq3, &params.eq4,
                                         &params.eq5, &params.eq6, &params.eq7, &params.eq8];
                        let labels = ["60", "150", "400", "1k", "2.5k", "5k", "8k", "12k"];
                        for (i, p) in eq_params.iter().enumerate() {
                            eq_fader(ui, setter, p, labels[i], 38.0, layout::LEFT_FADER_H);
                        }
                    });
                    ui.add_space(2.0);
                    ui.label(egui::RichText::new("Band gains in dB · drag faders · double-click resets")
                        .color(MUTED).size(9.5));
                });

                // MIDDLE: multiband 330 + glue 302
                section_at(ui, rect(lay.mid_top),
                    "02 · Multiband Compressor", |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, setter, &params.mb_on, "");
                        if engaged_button(ui, "Auto suggest",
                                flash_active(ctx, "mr_mb_flash", 2.0)).clicked() {
                            mark_flash(ctx, "mr_mb_flash");
                            let pairs = [(input_curve[0], input_curve[1]),
                                         (input_curve[2], input_curve[3]),
                                         (input_curve[4], input_curve[5]),
                                         (input_curve[6], input_curve[7])];
                            let thr_params = [&params.mb1_thr, &params.mb2_thr,
                                              &params.mb3_thr, &params.mb4_thr];
                            let ratio_params = [&params.mb1_ratio, &params.mb2_ratio,
                                                &params.mb3_ratio, &params.mb4_ratio];
                            for band in 0..4 {
                                // Real measured band dynamics once analyzed;
                                // curve-based estimate before that.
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
                                setter.begin_set_parameter(thr_params[band]);
                                setter.set_parameter(thr_params[band], thr);
                                setter.end_set_parameter(thr_params[band]);
                                setter.begin_set_parameter(ratio_params[band]);
                                setter.set_parameter(ratio_params[band], ratio);
                                setter.end_set_parameter(ratio_params[band]);
                            }
                            if let Ok(mut s) = shared.lock() {
                                s.status = if reference.is_some() {
                                            "Multiband suggested toward the reference dynamics. Fine-tune below.".into()
                                        } else {
                                            "Multiband settings suggested. Fine-tune below.".into()
                                        };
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
                                knob(ui, setter, thr_params[band], "Threshold", 58.0);
                                knob(ui, setter, ratio_params[band], "Ratio", 58.0);
                                gr_meter(ui, mb_gr[band], 76.0);
                                ui.label(egui::RichText::new(
                                    format!("GR {:.1} dB", mb_gr[band]))
                                    .color(MUTED).size(9.5).monospace());
                            });
                        }
                    });
                });

                section_at(ui, rect(lay.mid_bottom),
                    "03 · Glue + Soft Clip", |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, setter, &params.bus_on, "Glue compressor");
                        if engaged_button(ui, "Auto suggest",
                                flash_active(ctx, "mr_glue_flash", 2.0)).clicked() {
                            mark_flash(ctx, "mr_glue_flash");
                            // Reference-aware: nudge by crest-factor difference
                            // (true peak minus integrated) vs the reference.
                            let (thr, ratio) = match &reference {
                                Some((_, _, ref_lufs, _, ref_peak)) if integrated > -60.0 => {
                                    let diff = ((true_peak - integrated)
                                        - (ref_peak - ref_lufs)).clamp(-8.0, 8.0);
                                    (((integrated + 2.0) - diff * 0.4).clamp(-40.0, -6.0),
                                     (2.0 + diff * 0.12).clamp(1.2, 4.5))
                                }
                                _ => ((integrated + 2.0).clamp(-40.0, -6.0), 2.0),
                            };
                            setter.begin_set_parameter(&params.bus_thr);
                            setter.set_parameter(&params.bus_thr, thr);
                            setter.end_set_parameter(&params.bus_thr);
                            setter.begin_set_parameter(&params.bus_ratio);
                            setter.set_parameter(&params.bus_ratio, ratio);
                            setter.end_set_parameter(&params.bus_ratio);
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        knob(ui, setter, &params.bus_thr, "Threshold", 50.0);
                        knob(ui, setter, &params.bus_ratio, "Ratio", 50.0);
                        knob(ui, setter, &params.bus_attack, "Attack", 50.0);
                        knob(ui, setter, &params.bus_release, "Release", 50.0);
                        knob(ui, setter, &params.clip_drive, "Soft clip drive", 58.0);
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
                    "04 · Front End", |ui| {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(78.0, 96.0),
                            egui::Layout::top_down(egui::Align::Center), |ui| {
                            toggle(ui, setter, &params.hpf_on, "Low cut");
                            knob(ui, setter, &params.hpf_freq, "Low cut", 44.0);
                        });
                        ui.separator();
                        ui.allocate_ui_with_layout(egui::vec2(222.0, 96.0),
                            egui::Layout::top_down(egui::Align::Center), |ui| {
                            toggle(ui, setter, &params.lowpass_on, "Low-pass (GLow)");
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
                        params.lowpass_res.value());
                });

                section_at(ui, rect(lay.right_mid),
                    "05 · Room Corrector — Monitor Only", |ui| {
                    ui.horizontal(|ui| {
                        let on = params.room_on.value();
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(96.0, 96.0), egui::Sense::click());
                        if response.clicked() {
                            setter.begin_set_parameter(&params.room_on);
                            setter.set_parameter(&params.room_on, !on);
                            setter.end_set_parameter(&params.room_on);
                        }
                        let painter = ui.painter();
                        let c = egui::pos2(rect.center().x, rect.top() + 40.0);
                        if on {
                            painter.circle_stroke(c, 34.0,
                                egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.5)));
                        }
                        painter.circle_filled(c, 30.0,
                            egui::Color32::from_rgb(30, 32, 35));
                        painter.circle_stroke(c, 30.0, egui::Stroke::new(2.5,
                            if on { VIOLET } else { MUTED.gamma_multiply(0.6) }));
                        let col = if on { STAR } else { MUTED };
                        for i in 0..24 {
                            let a0 = -std::f32::consts::FRAC_PI_2 + 0.6
                                + (std::f32::consts::TAU - 1.2) * i as f32 / 24.0;
                            let a1 = -std::f32::consts::FRAC_PI_2 + 0.6
                                + (std::f32::consts::TAU - 1.2) * (i + 1) as f32 / 24.0;
                            painter.line_segment(
                                [c + egui::vec2(a0.cos(), a0.sin()) * 14.0,
                                 c + egui::vec2(a1.cos(), a1.sin()) * 14.0],
                                egui::Stroke::new(3.0, col));
                        }
                        painter.line_segment(
                            [c + egui::vec2(0.0, -19.0), c + egui::vec2(0.0, -4.0)],
                            egui::Stroke::new(3.0, col));
                        painter.text(egui::pos2(c.x, rect.bottom() - 8.0),
                            egui::Align2::CENTER_CENTER,
                            if on { "● ENGAGED" } else { "OFF" },
                            egui::FontId::proportional(10.0),
                            if on { VIOLET } else { MUTED });
                        ui.allocate_ui_with_layout(egui::vec2(216.0, 96.0),
                            egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.label(egui::RichText::new(
                                "Corrects your room while you mix/master.")
                                .color(STAR).size(11.0));
                            ui.label(egui::RichText::new(
                                "Auto-bypassed during offline render — never prints.")
                                .color(PINK).size(11.0));
                        });
                    });
                });

                section_at(ui, rect(lay.right_bottom),
                    "App", |ui| {
                    if standalone {
                        if !update_status.is_empty() {
                            ui.label(egui::RichText::new(&update_status).color(CYAN).size(11.0));
                        }
                        ui.horizontal(|ui| {
                            if engaged_button(ui, "Check for updates",
                                    flash_active(ctx, "mr_check_flash", 2.0)).clicked() {
                                mark_flash(ctx, "mr_check_flash");
                                let shared2 = shared.clone();
                                std::thread::spawn(move || {
                                    let msg = match updater::fetch_latest() {
                                        Ok(info) if updater::is_newer(&info.version, VERSION) =>
                                            format!("Version {} is available. Use Reinstall / patch to install it.", info.version),
                                        Ok(_) => "You're up to date.".to_string(),
                                        Err(e) => format!("Update check failed: {e}"),
                                    };
                                    if let Ok(mut s) = shared2.lock() { s.update_status = msg; }
                                });
                            }
                            if engaged_button(ui, "Reinstall / patch",
                                    flash_active(ctx, "mr_reinstall_flash", 3.0)).clicked() {
                                mark_flash(ctx, "mr_reinstall_flash");
                                let shared2 = shared.clone();
                                std::thread::spawn(move || {
                                    let msg = match updater::fetch_latest() {
                                        Ok(info) if updater::is_newer(VERSION, &info.version) =>
                                            "Latest release is older than this copy — not downgrading.".to_string(),
                                        Ok(info) => match updater::download_and_launch(&info) {
                                            Ok(()) => "Installer launched — close this app to finish.".to_string(),
                                            Err(e) => format!("Reinstall failed: {e}"),
                                        },
                                        Err(e) => format!("Reinstall failed: {e}"),
                                    };
                                    if let Ok(mut s) = shared2.lock() { s.update_status = msg; }
                                });
                            }
                        });
                        ui.add_space(6.0);
                        if engaged_button(ui, "Screenshot",
                                flash_active(ctx, "mr_shot_flash", 2.0)).clicked() {
                            mark_flash(ctx, "mr_shot_flash");
                            // baseview (nih-plug standalone) does not
                            // deliver egui Screenshot events, so capture
                            // the window via Win32 instead. Status is
                            // always set — success or failure, never silent.
                            if let Ok(mut s) = shared.lock() {
                                s.status = "Capturing screenshot…".into();
                            }
                            let shared2 = shared.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(350));
                                let msg = match updater::capture_window_to_downloads() {
                                    Ok(name) => format!("Saved {name} to Downloads."),
                                    Err(e) => format!("Screenshot failed: {e}"),
                                };
                                if let Ok(mut s) = shared2.lock() { s.status = msg; }
                            });
                        }
                    } else {
                        ui.label(egui::RichText::new(
                            "Updates, reinstall, and screenshots live in the standalone app.")
                            .color(MUTED).size(11.0));
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(
                        "Knobs: drag vertically · Shift for fine · double-click resets")
                        .color(MUTED).size(9.5));
                });

                // ---- Footer status (22) ----
                ui.allocate_ui_at_rect(rect(lay.footer), |ui| {
                    if !status.is_empty() {
                        ui.label(egui::RichText::new(&status).color(CYAN).size(11.0));
                    }
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        },
    )
}
