//! Space-themed egui editor, v0.2.2 runtime-scaled layout (2K/4K patched) (no scrolling): custom rotary knobs,
//! parametric EQ graph, meter bridge, designed two-column layout.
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
const GREEN: egui::Color32 = egui::Color32::from_rgb(74, 199, 120);
const AMBER: egui::Color32 = egui::Color32::from_rgb(230, 170, 60);
const TRACK: egui::Color32 = egui::Color32::from_rgb(44, 54, 72);

/// Register Orbitron (SIL OFL 1.1, embedded) for the title only —
/// segmented sci-fi lettering like the Reality Shift artwork
/// (Shawn). Body UI stays clean neutral sans.
fn register_title_font(ctx: &egui::Context) {
    let id = egui::Id::new("mr_orbitron_registered");
    if ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) { return; }
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("orbitron".to_owned(),
        egui::FontData::from_static(
            include_bytes!("../assets/Orbitron.ttf")).into());
    fonts.families.insert(egui::FontFamily::Name("orbitron".into()),
        vec!["orbitron".to_owned()]);
    ctx.set_fonts(fonts);
    ctx.data_mut(|d| d.insert_temp(id, true));
}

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

/// Learning progress bar: fills as analysis settles; green
/// DONE / LOCKED at 100% (Shawn: "show a progress bar so I can
/// see when it's done").
fn progress_bar(ui: &mut egui::Ui, label: &str, frac: f32, done: bool,
                width: f32) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(width, 14.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, TRACK);
        let f = if done { 1.0 } else { frac.clamp(0.0, 0.99) };
        if f > 0.0 {
            let mut fill = rect;
            fill.set_right(rect.left() + rect.width() * f);
            painter.rect_filled(fill, 4.0, if done { GREEN } else { NEBULA });
        }
        ui.label(egui::RichText::new(if done {
                format!("{label} DONE / LOCKED")
            } else {
                format!("{label} learning {:.0}%", f * 100.0)
            }).color(if done { GREEN } else { STAR })
            .size(10.5).strong());
    });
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

/// Large physical-style toggle switch (Shawn, 2026-12-16: AUTO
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
            egui::Stroke::new(2.0, NEBULA.gamma_multiply(0.45)),
            egui::StrokeKind::Outside);
    }
    // Recessed track.
    painter.rect_filled(rect, 17.0,
        if on { NEBULA } else { egui::Color32::from_rgb(24, 30, 42) });
    painter.rect_stroke(rect, 17.0,
        egui::Stroke::new(1.5, if on { VIOLET } else { MUTED.gamma_multiply(0.8) }),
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
            egui::FontId::proportional(11.0), color);
        painter.text(egui::pos2(text_rect.center().x, text_rect.center().y + 8.0),
            egui::Align2::CENTER_CENTER, if on { "ON" } else { "OFF" },
            egui::FontId::proportional(12.0), color);
    }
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
        egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.35)), egui::StrokeKind::Inside);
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
            egui::Stroke::new(1.0, TRACK.gamma_multiply(0.55)));
        painter.text(egui::pos2(x, rect.bottom() - 8.0), egui::Align2::CENTER_CENTER,
            if f >= 1000.0 { format!("{}k", f / 1000.0) } else { format!("{f:.0}") },
            egui::FontId::proportional(8.5), MUTED);
    }
    for db in [-12.0f32, -6.0, 0.0, 6.0] {
        let y = y_of(db);
        painter.line_segment([egui::pos2(plot.left(), y),
                              egui::pos2(plot.right(), y)],
            egui::Stroke::new(if db == 0.0 { 1.5 } else { 1.0 },
                if db == 0.0 { MUTED.gamma_multiply(0.8) }
                else { TRACK.gamma_multiply(0.55) }));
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
                if f >= 1000.0 { format!("{}k", f / 1000.0) }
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
            2 => &[(1, CYAN), (2, PINK)],
            3 => &[(3, CYAN), (4, PINK)],
            _ => &[(0, VIOLET)],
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
    let resp_at = |f: f32| crate::dsp::eq_response_db(
        48000.0, f, &params.eq_freqs(), &params.eq_qs(),
        &gains, &params.eq_types());
    let after: [f32; EQ_BANDS] = std::array::from_fn(
        |i| resp_at(params.eq_freqs()[i]));
    let resp_pts: Vec<egui::Pos2> = (0..=160).map(|i| {
        let lf = fmin.ln() + (fmax.ln() - fmin.ln()) * i as f32 / 160.0;
        egui::pos2(x_of(lf.exp()), y_of(resp_at(lf.exp())))
    }).collect();
    let zero_y = y_of(0.0);
    for w in resp_pts.windows(2) {
        let quad = vec![w[0], w[1],
            egui::pos2(w[1].x, zero_y), egui::pos2(w[0].x, zero_y)];
        painter.add(egui::Shape::convex_polygon(
            quad, NEBULA.gamma_multiply(0.22), egui::Stroke::NONE));
    }
    if let Some(r) = reference {
        stroke_curve(&smooth(r), CYAN.gamma_multiply(0.55), 1.5);
    }
    stroke_curve(&smooth(input), VIOLET.gamma_multiply(0.55), 1.5);
    stroke_curve(&resp_pts, NEBULA, 3.0);
    // True parametric nodes (Shawn): drag = frequency/gain,
    // scroll over a node = Q, double-click resets the band.
    let freqs = params.eq_freqs();
    let qs = params.eq_qs();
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
            if selected == i { STAR } else { NEBULA });
        painter.circle_stroke(pt, r, egui::Stroke::new(1.5,
            if selected == i { NEBULA } else { STAR }));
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
    let legend = [("Response", NEBULA), ("Reference", CYAN), ("Your track", VIOLET)];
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
        egui::vec2(width, 26.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(hrect, 3.0, TRACK);
    let ty = hrect.bottom() - ((-14.0f32 + 30.0) / 24.0) * hrect.height();
    painter.line_segment(
        [egui::pos2(hrect.left(), ty), egui::pos2(hrect.right(), ty)],
        egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.8)));
    painter.text(egui::pos2(hrect.right() - 3.0, ty - 6.0),
        egui::Align2::RIGHT_CENTER, "-14",
        egui::FontId::proportional(8.5), NEBULA);
    if hist.len() > 1 {
        let pts: Vec<egui::Pos2> = hist.iter().enumerate()
            .map(|(i, v)| egui::pos2(
                hrect.left() + hrect.width() * i as f32 / 239.0,
                hrect.bottom() - (((*v + 30.0) / 24.0)
                    .clamp(0.0, 1.0)) * hrect.height()))
            .collect();
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]],
                egui::Stroke::new(1.5, CYAN));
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
            cell(ui, 46.0, 82.0, |ui| {
                let frac = (-gr / 12.0).clamp(0.0, 1.0);
                let peak_frac = (-peaks[i] / 12.0).clamp(0.0, 1.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(16.0, 44.0), egui::Sense::hover());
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
                  lp_on: bool, lp_freq: f32, lp_res: f32,
                  spectrum: &[f32; 64]) {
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
                quad, VIOLET.gamma_multiply(0.14), egui::Stroke::NONE));
            painter.line_segment([w[0], w[1]],
                egui::Stroke::new(1.5, VIOLET.gamma_multiply(0.75)));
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
    ("The workflow", "1. Load a reference track (Load reference…).\n2. Play your song through once — the plugin analyzes its tonal curve and loudness live.\n3. Flip the big AUTO switch in Reference Match ON (full chain: EQ + multiband + glue; the 'Auto match EQ only' button learns just the EQ): it learns during playthrough — matching EQ to the reference and dialing multiband + glue — then locks the settings and switches itself off (AUTO locked). Progress bars by the AUTO switch, Auto Loudness switch, section Auto suggest buttons, and in the wizards fill as learning settles and turn green DONE / LOCKED at 100%. Re-engage to re-learn. Set Amount and drag the EQ nodes any time — they never fight AUTO. Touching a multiband/glue knob switches AUTO off and hands you manual control; settings stay where they are.\n4. AUTO compression is gentle (~1-3 dB GR) with per-band makeup gain so perceived volume is preserved. Watch the GR bars — a little movement is glue, constant deep GR is squashing.\n5. Add Soft Clip Drive for perceived loudness if needed.\n6. Flip Auto loudness ON in the bridge: it learns during playthrough, then locks a fixed output gain for your LUFS target (-14 default for Spotify / DistroKid, ceiling -1.0 dBTP) and switches itself off. Render uses the locked gain; re-engage to re-learn after changes. Preset loads keep the locked gain and never switch AUTO/auto-loudness off.\n7. A/B against the reference (level-matched) to check your work.\nDesigned so you have to try real hard to make a master sound bad: auto corrections are capped gentle, the limiter ceiling is always enforced after output gain (gain can never push past it), soft clip never hard-clips, and warnings appear for hot input, deep GR, excessive drive, or targets far from -14. The INPUT LEVEL traffic light in the bridge is live: red TOO HOT (peaks above -1 dB or RMS above -12), amber TOO QUIET, green JUST RIGHT, grey NO SIGNAL. Mono check + correlation meter in the bridge warn when mono would cancel. Undo (header) steps back through auto/preset changes. LUFS history graph in the loudness bridge. EQ is a true parametric: numbered draggable nodes (freq/gain), scroll for Q, selected-node readout with filter type. Wizard button (header) walks the whole workflow step by step; each Auto suggest/Auto match button opens its own mini-wizard ending in Apply/Discard.\n8. Rendering/bounce: locked settings and locked loudness gain apply fixed; anything still learning freezes at its current values for the render (learning only advances in realtime playback), and the room corrector auto-bypasses so it never prints."),
    ("Loudness bridge", "Integrated is the whole-song loudness Spotify measures; Short-term and Momentary are live. True peak must stay at or below the ceiling (-1.0 dBTP default). The GR strip shows every compressor: multiband Low / Low-mid / High-mid / High, Glue, and Limiter — bar, number, and peak-hold tick."),
    ("Reference Match", "Parametric-EQ view: steel curve is the reference, light blue is your track, bright blue with band nodes is your track after EQ (AUTO correction x Amount + node gains); the filled area is the correction. Drag the numbered nodes to fine-tune on top of the auto dial. Amount scales how much of the correction applies."),
    ("Front End", "Low cut removes sub rumble (30 Hz default). Low-pass is your GLow replacement — Gain / Cut Off / Resonance, wide open by default. The curve shows the combined response live."),
    ("Multiband + Glue + Soft Clip", "Multiband compresses four bands separately; Glue is the bus compressor for cohesion; Soft Clip shaves transients smoothly for loudness without hard clipping. The big AUTO switch (Reference Match) learns all of it; the individual Auto suggest buttons learn just their section. Everything auto learns during playthrough and locks when settled — no one-shot guesses, no continuous riding. Touching multiband/glue knobs during big-AUTO learning switches it off for manual control."),
    ("Room Corrector", "Off by default. Power button plus Frequency / Gain / Q knobs below it (defaults 120 Hz / -15 dB / Q 10, your TB EQ notch). Corrects your room while you mix and master — monitor only. It auto-bypasses during offline render, so it never prints into your bounce. Presets include these settings."),
    ("Standalone app", "Screenshot saves the window to Downloads. Check for updates / Reinstall / patch keep the app and plugin current (never downgrades)."),
    ("Presets vs reference", "Preset = starting point; reference = target. Loading a reference changes nothing by itself. Flipping AUTO on overrides the preset's EQ with the reference match (Amount blends how much) and nudges compressor settings from wherever the preset put them. Loading a preset keeps AUTO/auto-loudness state and the locked loudness gain. Remove reference clears the reference curve/A-B; settings stay."),
    ("Advisor (optional) — how to use", "Off by default and fully optional: no polling, no startup cost, nothing happens until you press Advisor in the header and then Ask advisor. It needs Ollama running locally (localhost:11434 — same setup as File Namer AI); if it isn't reachable, the panel just says so and everything else works. Type a question (or leave it blank for a general read), pick the model name in the Model box (remembered between sessions), and press Ask advisor. It reads the measurements — curve difference vs reference, compressor gain reduction, LUFS/true peak, current settings, preset — and suggests concrete tweaks in plain language. Limits: it cannot hear your audio, only the numbers; it never changes settings itself, you turn the knobs; answers take as long as your local model takes."),
    ("Presets", "Header selector: ◀ ▶ steps through presets, the dropdown groups them by genre (Metal, Deathcore, Rock, Pop, Hip-Hop, EDM, Country, Jazz, Classical, Acoustic, R&B, Punk, Indie, Cinematic, Podcast, plus Default/Flat and Spotify Ready). Every factory preset targets -14 LUFS / -1.0 dBTP ceiling (genre character is in EQ/compression/drive; Target knob stays adjustable after loading). Restore preset resets everything to the selected preset's saved values (undoing AUTO/manual changes). Save preset… stores every parameter (room corrector included) as a file in Documents/Mastering Reality/Presets; Delete removes a user preset. Works in the VST3 and standalone."),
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
    ]
}

fn bool_params(params: &MasteringParams) -> Vec<(&'static str, &BoolParam)> {
    vec![
        ("hpf_on", &params.hpf_on), ("lowpass_on", &params.lowpass_on),
        ("mb_on", &params.mb_on), ("bus_on", &params.bus_on),
        ("room_on", &params.room_on), ("ab_ref", &params.ab_ref),
        ("auto_on", &params.auto_on),
        ("auto_loudness_on", &params.auto_loudness_on),
    ]
}


/// Snapshot/restore compressor params for wizard Apply/Discard.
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
    // AUTO and Auto loudness are session switches, not preset
    // content (Shawn: "auto loudness should just remain on if I
    // want to hit those LUFS targets"): loading a preset must NOT
    // switch them off. AUTO stays on and re-dials from the preset;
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
        setter.set_parameter(param, !matches!(id, "ab_ref" | "auto_on" | "auto_loudness_on" | "room_on")); // defaults: all on except A/B + AUTO switches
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
                 s.auto_eq, s.status.clone(), s.update_status.clone(), s.standalone,
                 s.live_spectrum, s.live_modes, s.recent_lufs, s.input_peak_db, s.input_rms_db, s.correlation,
                 s.live_input_peak_db, s.live_input_rms_db)
            };
            let (momentary, short_term, integrated, true_peak, lim_gr, bus_gr,
                 mb_gr, input_curve, analyzed, reference, input_dyn, auto_eq, status,
                 update_status, standalone, live_spectrum, live_modes, recent_lufs,
                 input_peak_db, input_rms_db, correlation,
                 live_input_peak_db, live_input_rms_db) = snap;

            // ---- AUTO engine (one switch, Shawn 2026-12-16) ----
            // AUTO on: reference EQ match (if loaded+analyzed) +
            // multiband/glue auto-suggest, re-applied smoothly every
            // 0.8s as analysis refines (lerped, deadbanded — no
            // zipper/jitter). Touching an auto-controlled knob (or
            // loading a preset) disengages AUTO; settings stay.
            // EQ nodes + Amount are fine-tune and never disengage.
            // Auto loudness on: output gain maintained to hit the
            // LUFS target; touching Output gain disengages it.
            {
                // Target LUFS: whole numbers only — snap any
                // fractional value (knob drag, automation, old
                // preset) to the nearest integer.
                let t = params.target_lufs.value();
                if (t - t.round()).abs() > 0.001 {
                    setter.begin_set_parameter(&params.target_lufs);
                    setter.set_parameter(&params.target_lufs, t.round());
                    setter.end_set_parameter(&params.target_lufs);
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
                // Manual-touch detection must ignore AUTO's own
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
                    if let Ok(mut s) = shared.lock() {
                        s.status = "AUTO off — manual control. Settings stay where they are.".into();
                    }
                } else if auto_on {
                    // Learn-then-lock (Shawn): AUTO refines while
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
                        // EQ match toward the reference.
                        if let Some((_, ref_curve, _, _, _)) = &reference {
                            if analyzed {
                                let suggestion = suggest_eq(&input_curve, ref_curve);
                                if let Ok(mut s) = shared.lock() {
                                    for i in 0..EQ_BANDS {
                                        s.auto_eq[i] = if first { suggestion[i] }
                                            else { s.auto_eq[i]
                                                + (suggestion[i] - s.auto_eq[i]) * 0.3 };
                                    }
                                }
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
                                if let Ok(mut sh) = shared.lock() {
                                    sh.status = "AUTO locked — settings fixed. Re-engage to re-learn.".into();
                                }
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_done_auto"), true));
                            }
                        }
                        if first {
                            if let Ok(mut s) = shared.lock() {
                                s.status = if reference.is_some() {
                                    "AUTO on — matching EQ + dynamics to the reference. Touch a compressor knob to take manual control.".into()
                                } else {
                                    "AUTO on — dialing multiband + glue from your track. Load a reference for EQ match too.".into()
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
                // targets/tuning as big AUTO; absolute/idempotent.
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
                                if let Some((_, ref_curve, _, _, _)) = &reference {
                                    if analyzed {
                                        let suggestion = suggest_eq(&input_curve, ref_curve);
                                        if let Ok(mut sh) = shared.lock() {
                                            for i in 0..EQ_BANDS {
                                                let d = suggestion[i] - sh.auto_eq[i];
                                                max_move = max_move.max(d.abs());
                                                sh.auto_eq[i] += d * 0.35;
                                            }
                                        }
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
                    loud_ctl.begin_learning();
                }
                ctx.data_mut(|d| d.insert_temp(loud_prev_id, loud_on_now));
                if loud_on_now && !offline {
                    if loud_ctl.manual_touch(now, params.output_gain.value()) {
                        setter.begin_set_parameter(&params.auto_loudness_on);
                        setter.set_parameter(&params.auto_loudness_on, false);
                        setter.end_set_parameter(&params.auto_loudness_on);
                        loud_ctl.learning = false;
                        if let Ok(mut s) = shared.lock() {
                            s.status = "Auto loudness off — output gain is manual.".into();
                        }
                    } else {
                        match loud_ctl.tick(now, recent_lufs, short_term,
                            params.target_lufs.value(),
                            params.output_gain.value()) {
                            crate::loudness::LoudAction::SetGain(g) => {
                                setter.begin_set_parameter(&params.output_gain);
                                setter.set_parameter(&params.output_gain, g);
                                setter.end_set_parameter(&params.output_gain);
                            }
                            crate::loudness::LoudAction::Lock(g) => {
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
                            .font(egui::FontId::new(20.0,
                                egui::FontFamily::Name("orbitron".into())))
                            .color(STAR));
                        ui.label(egui::RichText::new(format!("v{VERSION}"))
                            .color(CYAN).size(12.0));
                        let advisor_id = egui::Id::new("mr_advisor_open");
                        let mut advisor_open = ctx.data(|d| d.get_temp::<bool>(advisor_id)).unwrap_or(false);
                        if engaged_button(ui, if advisor_open { "✕ Advisor" } else { "Advisor" }, advisor_open).clicked() {
                            advisor_open = !advisor_open;
                            ctx.data_mut(|d| {
                                d.insert_temp(advisor_id, advisor_open);
                                if advisor_open {
                                    // One overlay at a time.
                                    d.insert_temp(egui::Id::new("mr_manual_open"), false);
                                    d.insert_temp(egui::Id::new("mr_wizard_mode"), String::new());
                                }
                            });
                        }
                        let manual_id = egui::Id::new("mr_manual_open");
                        let mut manual_open = ctx.data(|d| d.get_temp::<bool>(manual_id)).unwrap_or(false);
                        if engaged_button(ui, if manual_open { "✕ Manual" } else { "? Manual" }, manual_open).clicked() {
                            manual_open = !manual_open;
                            ctx.data_mut(|d| {
                                d.insert_temp(manual_id, manual_open);
                                if manual_open {
                                    d.insert_temp(egui::Id::new("mr_advisor_open"), false);
                                    d.insert_temp(egui::Id::new("mr_wizard_mode"), String::new());
                                }
                            });
                        }
                        {
                            let undo_id = egui::Id::new("mr_undo_stack");
                            let stack = ctx.data(|d| d.get_temp::<
                                Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                .unwrap_or_default();
                            if ui.add_enabled(!stack.is_empty(),
                                egui::Button::new(format!("Undo ({})", stack.len())))
                                .clicked() {
                                let mut stack = stack;
                                if let Some((snap, eq, gain)) = stack.pop() {
                                    comp_restore(setter, &params, &snap);
                                    setter.begin_set_parameter(&params.output_gain);
                                    setter.set_parameter(&params.output_gain, gain);
                                    setter.end_set_parameter(&params.output_gain);
                                    if let Ok(mut sh) = shared.lock() {
                                        sh.auto_eq = eq;
                                        sh.status = "Undone.".into();
                                    }
                                }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                        }
                        if engaged_button(ui, "Wizard",
                                !ctx.data(|d| d.get_temp::<String>(
                                    egui::Id::new("mr_wizard_mode")))
                                    .unwrap_or_default().is_empty()).clicked() {
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_wizard_mode"),
                                              "main".to_string());
                                d.insert_temp(egui::Id::new("mr_advisor_open"), false);
                                d.insert_temp(egui::Id::new("mr_manual_open"), false);
                                d.insert_temp(egui::Id::new("mr_wizard_step"), 0usize);
                            });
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
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &all_presets[next].clone());
                            // Preset load is not a manual touch:
                            // AUTO re-dials from the preset,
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
                            .width(214.0)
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
                                        {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &preset);
                            // Preset load is not a manual touch:
                            // AUTO re-dials from the preset,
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
                        if engaged_button(ui, "▶",
                                flash_active(ctx, "mr_preset_next_flash", 0.8)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_next_flash");
                            let next = (idx + 1) % all_presets.len();
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value()));
                                if stack.len() > 20 { stack.remove(0); }
                                ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                            }
                            apply_preset(setter, &params, &all_presets[next].clone());
                            // Preset load is not a manual touch:
                            // AUTO re-dials from the preset,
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
                        // Restore preset defaults (Shawn): reset
                        // every parameter to the selected preset's
                        // saved values, undoing AUTO/manual changes.
                        // Absolute and idempotent; AUTO/auto-
                        // loudness switches keep their state.
                        if engaged_button(ui, "Restore preset",
                                flash_active(ctx, "mr_preset_restore_flash", 1.5)).clicked()
                                && !all_presets.is_empty() {
                            mark_flash(ctx, "mr_preset_restore_flash");
                            {
                                let undo_id = egui::Id::new("mr_undo_stack");
                                let mut stack = ctx.data(|d| d.get_temp::<
                                    Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                    .unwrap_or_default();
                                stack.push((comp_snapshot(&params), auto_eq,
                                            params.output_gain.value()));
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
                            if let Ok(mut sh) = shared.lock() {
                                sh.status = format!("Restored preset defaults: {current}.");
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

                // ---- Guided wizard (optional; drives existing
                // features, replaces main area, no scrolling) ----
                {
                    let mode_id = egui::Id::new("mr_wizard_mode");
                    let mode = ctx.data(|d| d.get_temp::<String>(mode_id))
                        .unwrap_or_default();
                    if !mode.is_empty() {
                        let step_id = egui::Id::new("mr_wizard_step");
                        let mut step = ctx.data(|d| d.get_temp::<usize>(step_id))
                            .unwrap_or(0);
                        let close = |ctx: &egui::Context| {
                            ctx.data_mut(|d| d.insert_temp(mode_id, String::new()));
                        };
                        let title = match mode.as_str() {
                            "eq" => "Auto match EQ — wizard",
                            "mb" => "Multiband Auto suggest — wizard",
                            "glue" => "Glue Auto suggest — wizard",
                            _ => "Mastering wizard — step by step",
                        };
                        section_at(ui, rect(lay.manual), title, |ui| {
                            let big = |ui: &mut egui::Ui, t: &str| {
                                ui.label(egui::RichText::new(t).color(STAR).size(16.0));
                                ui.add_space(8.0);
                            };
                            let check = |ui: &mut egui::Ui, done: bool, t: &str| {
                                ui.label(egui::RichText::new(format!(
                                    "{} {t}", if done { "✓" } else { "○" }))
                                    .color(if done { NEBULA } else { MUTED }).size(14.0));
                            };
                            if mode == "main" {
                                let steps = ["Load reference", "Play through",
                                    "AUTO learn", "Auto Loudness", "A/B check", "Done"];
                                ui.horizontal(|ui| {
                                    for (i, name) in steps.iter().enumerate() {
                                        ui.label(egui::RichText::new(format!(
                                            "{} {name}", if i < step { "✓" }
                                            else if i == step { "●" } else { "○" }))
                                            .color(if i == step { NEBULA } else { MUTED })
                                            .strong().size(13.0));
                                        ui.separator();
                                    }
                                });
                                ui.add_space(14.0);
                                match step {
                                    0 => {
                                        big(ui, "Step 1 — Load a reference track (optional but recommended). Its tonal curve and dynamics become the target. Or skip and AUTO works from your track alone.");
                                        check(ui, reference.is_some(),
                                            if reference.is_some() { "Reference loaded" } else { "No reference yet" });
                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            if engaged_button(ui, "Load reference…", reference.is_some()).clicked() {
                                                let shared2 = shared.clone();
                                                std::thread::spawn(move || {
                                                    if let Some(path) = rfd::FileDialog::new()
                                                        .add_filter("Audio", &["mp3", "wav", "flac"])
                                                        .pick_file() {
                                                        match load_reference(&path) {
                                                            Ok(info) => {
                                                                if let Ok(mut sh) = shared2.lock() {
                                                                    sh.status = format!("Reference loaded: {}", info.name);
                                                                    sh.reference = Some(Arc::new(info));
                                                                }
                                                            }
                                                            Err(e) => {
                                                                if let Ok(mut sh) = shared2.lock() {
                                                                    sh.status = format!("Reference load failed: {e}");
                                                                }
                                                            }
                                                        }
                                                    }
                                                });
                                            }
                                            if engaged_button(ui, "Skip reference", false).clicked() {
                                                step = 1;
                                            }
                                        });
                                    }
                                    1 => {
                                        big(ui, "Step 2 — Play your song through in the DAW. The plugin analyzes its curve and loudness live. Let it play at least through a loud section.");
                                        check(ui, analyzed, "Analysis running");
                                        check(ui, integrated > -60.0,
                                            &format!("Integrated loudness measured: {integrated:.1} LUFS"));
                                        check(ui, input_peak_db <= -1.0,
                                            &format!("Input peaks {input_peak_db:.1} dB (want headroom, ideally below -3)"));
                                        if input_peak_db > -3.0 && input_peak_db < 20.0 {
                                            ui.label(egui::RichText::new(format!(
                                                "Input is hot. Trim input sets {:.1} dB for -6 dB peak headroom (absolute, safe to press again).",
                                                -6.0 - input_peak_db)).color(PINK).size(13.0));
                                            if engaged_button(ui, "Trim input to -6 dB headroom", false).clicked() {
                                                setter.begin_set_parameter(&params.input_trim);
                                                setter.set_parameter(&params.input_trim,
                                                    (-6.0 - input_peak_db).clamp(-24.0, 12.0));
                                                setter.end_set_parameter(&params.input_trim);
                                            }
                                        }
                                    }
                                    2 => {
                                        big(ui, "Step 3 — AUTO learn: matches EQ to the reference and dials multiband + glue while the song plays, then locks when settled and switches itself off.");
                                        check(ui, params.auto_on.value(), "AUTO learning");
                                        {
                                            let done = ctx.data(|d| d.get_temp::<bool>(
                                                egui::Id::new("mr_done_auto"))).unwrap_or(false);
                                            if params.auto_on.value() || done {
                                                progress_bar(ui, "AUTO",
                                                    stored_progress(ctx, "mr_auto_learn_start",
                                                        "mr_auto_stable", 20.0, analyzed),
                                                    done && !params.auto_on.value(), 420.0);
                                            }
                                        }
                                        ui.add_space(10.0);
                                        if engaged_button(ui, "Start AUTO learning", params.auto_on.value()).clicked()
                                            && !params.auto_on.value() {
                                            setter.begin_set_parameter(&params.auto_on);
                                            setter.set_parameter(&params.auto_on, true);
                                            setter.end_set_parameter(&params.auto_on);
                                        }
                                    }
                                    3 => {
                                        big(ui, "Step 4 — Auto Loudness: learns during playthrough, locks a fixed output gain for -14 LUFS (Spotify / DistroKid), switches itself off.");
                                        check(ui, params.auto_loudness_on.value(), "Auto Loudness learning");
                                        {
                                            let done = ctx.data(|d| d.get_temp::<bool>(
                                                egui::Id::new("mr_done_loud"))).unwrap_or(false);
                                            if params.auto_loudness_on.value() || done {
                                                let frac = ctx.data(|d| d.get_temp::<f32>(
                                                    egui::Id::new("mr_prog_loud"))).unwrap_or(0.0);
                                                progress_bar(ui, "Auto Loudness", frac,
                                                    done && !params.auto_loudness_on.value(), 420.0);
                                            }
                                        }
                                        ui.add_space(10.0);
                                        if engaged_button(ui, "Start Auto Loudness learning", params.auto_loudness_on.value()).clicked()
                                            && !params.auto_loudness_on.value() {
                                            setter.begin_set_parameter(&params.auto_loudness_on);
                                            setter.set_parameter(&params.auto_loudness_on, true);
                                            setter.end_set_parameter(&params.auto_loudness_on);
                                        }
                                    }
                                    4 => {
                                        big(ui, "Step 5 — A/B check against the reference (level-matched, so louder doesn't fool you). Toggle A/B and listen for tone, not volume.");
                                        ui.add_space(10.0);
                                        toggle(ui, setter, &params.ab_ref, "A/B (level-matched)");
                                    }
                                    _ => {
                                        big(ui, "Done — render checklist:");
                                        check(ui, true, "Export 24-bit WAV (DistroKid/Spotify ready)");
                                        check(ui, true, "Room corrector auto-bypassed on render — never prints");
                                        check(ui, true, "Locked settings + locked loudness gain apply fixed");
                                        check(ui, correlation >= 0.0,
                                            &format!("Mono compatibility (correlation {correlation:+.2}) — check Mono in the bridge"));
                                        check(ui, true_peak <= -0.9,
                                            &format!("True peak {true_peak:.1} dBTP (ceiling -1.0)"));
                                        ui.label(egui::RichText::new(
                                            "Re-engage AUTO or Auto Loudness anytime to re-learn after changes.")
                                            .color(MUTED).size(13.0));
                                    }
                                }
                                ui.add_space(18.0);
                                ui.horizontal(|ui| {
                                    if step > 0 && engaged_button(ui, "◀ Back", false).clicked() {
                                        step -= 1;
                                    }
                                    let can_next = match step {
                                        0 => reference.is_some(),
                                        1 => analyzed && integrated > -60.0,
                                        _ => step < 5,
                                    };
                                    if step < 5 {
                                        if ui.add_enabled(can_next,
                                            egui::Button::new("Next ▶")).clicked() {
                                            step += 1;
                                        }
                                        if !can_next {
                                            ui.label(egui::RichText::new(
                                                "(complete this step first, or Skip where offered)")
                                                .color(MUTED).size(11.0));
                                        }
                                    } else if engaged_button(ui, "Finish", true).clicked() {
                                        close(ctx);
                                    }
                                    if engaged_button(ui, "Close wizard", false).clicked() {
                                        close(ctx);
                                    }
                                });
                            } else {
                                // Mini wizard: play -> learn -> review
                                // Apply/Discard (nothing changes
                                // without approval: Discard restores
                                // the snapshot taken at Start).
                                let key = mode.as_str();
                                let learn_id = egui::Id::new(format!("mr_learn_{key}"));
                                let learning = ctx.data(|d|
                                    d.get_temp::<bool>(learn_id)).unwrap_or(false);
                                match step {
                                    0 => {
                                        big(ui, match key {
                                            "eq" => "Auto match EQ: play your song through; it learns the reference curve match and settles. You review before anything is kept.",
                                            "mb" => "Multiband Auto suggest: play your song through; it learns thresholds/ratios/makeup per band and settles. You review before anything is kept.",
                                            _ => "Glue Auto suggest: play your song through; it learns threshold/ratio/makeup and settles. You review before anything is kept.",
                                        });
                                        if key == "eq" {
                                            check(ui, reference.is_some(),
                                                if reference.is_some() { "Reference loaded" } else { "Load a reference first (Reference Match section)" });
                                        }
                                        check(ui, analyzed, "Analysis running — play the song");
                                        ui.add_space(10.0);
                                        let can = analyzed && (key != "eq" || reference.is_some());
                                        if ui.add_enabled(can,
                                            egui::Button::new("Start learning")).clicked() {
                                            // Snapshot for Discard.
                                            let snap: Vec<f32> = comp_snapshot(&params);
                                            ctx.data_mut(|d| {
                                                d.insert_temp(egui::Id::new("mr_wizard_snap"), snap);
                                                d.insert_temp(egui::Id::new("mr_wizard_snap_eq"), auto_eq);
                                                d.insert_temp(learn_id, true);
                                                d.insert_temp(egui::Id::new(format!("mr_learn_{key}_start")),
                                                    ctx.input(|i| i.time));
                                                d.insert_temp(egui::Id::new(format!("mr_learn_{key}_stable")), 0u8);
                                                d.insert_temp(egui::Id::new(format!("mr_done_{key}")), false);
                                            });
                                            step = 1;
                                        }
                                    }
                                    1 => {
                                        big(ui, "Learning… keep the song playing. Settings ease toward the suggestion; it settles and locks on its own (about 15+ seconds of play).");
                                        check(ui, learning, "Learning in progress");
                                        progress_bar(ui, "Learning",
                                            stored_progress(ctx,
                                                &format!("mr_learn_{key}_start"),
                                                &format!("mr_learn_{key}_stable"),
                                                15.0, analyzed),
                                            !learning, 420.0);
                                        check(ui, !learning, "Settled / locked");
                                        ui.add_space(10.0);
                                        if !learning {
                                            step = 2;
                                        } else if engaged_button(ui, "Stop learning now", false).clicked() {
                                            ctx.data_mut(|d| d.insert_temp(learn_id, false));
                                            step = 2;
                                        }
                                    }
                                    _ => {
                                        big(ui, "Review the learned settings on the section behind this wizard (Close to peek), then Apply to keep them or Discard to restore exactly what you had.");
                                        match key {
                                            "mb" => {
                                                let labels = ["Low", "Low-mid", "High-mid", "High"];
                                                for band in 0..4 {
                                                    ui.label(egui::RichText::new(format!(
                                                        "{}: threshold {:.1} dB · ratio {:.1} · makeup +{:.1} dB · GR {:.1} dB",
                                                        labels[band],
                                                        params.mb_params()[band].0,
                                                        params.mb_params()[band].1,
                                                        params.mb_makeup()[band],
                                                        mb_gr[band]))
                                                        .color(STAR).size(14.0).monospace());
                                                }
                                            }
                                            "glue" => {
                                                ui.label(egui::RichText::new(format!(
                                                    "Threshold {:.1} dB · ratio {:.1} · makeup +{:.1} dB · GR {:.1} dB",
                                                    params.bus_thr.value(), params.bus_ratio.value(),
                                                    params.bus_makeup.value(), bus_gr))
                                                    .color(STAR).size(14.0).monospace());
                                            }
                                            _ => {
                                                for i in 0..EQ_BANDS {
                                                    ui.label(egui::RichText::new(format!(
                                                        "{:.0} Hz: {:+.1} dB",
                                                        EQ_FREQS[i], auto_eq[i] * params.eq_amount.value()))
                                                        .color(STAR).size(14.0).monospace());
                                                }
                                            }
                                        }
                                        ui.add_space(14.0);
                                        ui.horizontal(|ui| {
                                            if engaged_button(ui, "Apply", true).clicked() {
                                                if let Ok(mut sh) = shared.lock() {
                                                    sh.status = "Applied learned settings.".into();
                                                }
                                                close(ctx);
                                            }
                                            if engaged_button(ui, "Discard", false).clicked() {
                                                if let Some(snap) = ctx.data(|d|
                                                    d.get_temp::<Vec<f32>>(egui::Id::new("mr_wizard_snap"))) {
                                                    comp_restore(setter, &params, &snap);
                                                }
                                                if let Some(eq) = ctx.data(|d|
                                                    d.get_temp::<[f32; EQ_BANDS]>(egui::Id::new("mr_wizard_snap_eq"))) {
                                                    if let Ok(mut sh) = shared.lock() {
                                                        sh.auto_eq = eq;
                                                    }
                                                }
                                                if let Ok(mut sh) = shared.lock() {
                                                    sh.status = "Discarded — previous settings restored.".into();
                                                }
                                                close(ctx);
                                            }
                                        });
                                    }
                                }
                                ui.add_space(18.0);
                                if engaged_button(ui, "Close wizard", false).clicked() {
                                    close(ctx);
                                }
                            }
                        });
                        ctx.data_mut(|d| d.insert_temp(step_id, step));
                        ctx.request_repaint_after(std::time::Duration::from_millis(33));
                        return;
                    }
                }

                // ---- Meter bridge (158) ----
                section_at(ui, rect(lay.bridge),
                    "Loudness — Spotify / DistroKid", |ui| {
                    ui.horizontal_top(|ui| {
                        cell(ui, 118.0, 104.0, |ui| {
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
                        // Live input traffic light (Shawn): red too
                        // hot, amber too quiet, green just right.
                        cell(ui, 104.0, 104.0, |ui| {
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
                                gr_meter(ui, lim_gr, 140.0);
                                ui.label(egui::RichText::new(format!("{lim_gr:.1} dB"))
                                    .color(STAR).size(10.5).monospace());
                            });
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            knob(ui, setter, &params.target_lufs, "Target", 52.0);
                            knob(ui, setter, &params.output_gain, "Output gain", 52.0);
                            knob(ui, setter, &params.ceiling, "Ceiling", 52.0);
                        });
                        ui.vertical(|ui| {
                            // Auto loudness is a toggle: ON maintains
                            // the LUFS target, OFF is manual gain.
                            if big_switch(ui, if params.auto_loudness_on.value() { "Auto loudness learning" } else { "Auto loudness" },
                                    params.auto_loudness_on.value(), 150.0) {
                                {
                                    let undo_id = egui::Id::new("mr_undo_stack");
                                    let mut stack = ctx.data(|d| d.get_temp::<
                                        Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                        .unwrap_or_default();
                                    stack.push((comp_snapshot(&params), auto_eq,
                                                params.output_gain.value()));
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
                                        58.0);
                                }
                            }
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                toggle(ui, setter, &params.mono_check, "Mono");
                                ui.label(egui::RichText::new(format!(
                                    "corr {correlation:+.2}"))
                                    .color(if correlation < 0.0 { PINK }
                                           else if correlation < 0.3 { NEBULA }
                                           else { CYAN })
                                    .size(11.0).monospace());
                            });
                            if correlation < 0.0 {
                                ui.label(egui::RichText::new(
                                    "⚠ Negative correlation — mono will lose level/cancel.")
                                    .color(PINK).size(10.0));
                            }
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
                            lufs_history(ui, ctx, short_term, 276.0);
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
                                                    "Reference loaded: {} ({:.1} LUFS). Play your song through, then flip AUTO on.",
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
                        toggle(ui, setter, &params.ab_ref, "A/B (level-matched)");
                        // Big AUTO switch lives with Reference
                        // Match (Shawn: "the big auto on/off
                        // should be near reference match").
                                                if big_switch(ui, if params.auto_on.value() { "AUTO learning" } else { "AUTO" }, params.auto_on.value(), 190.0) {
                            {
                                    let undo_id = egui::Id::new("mr_undo_stack");
                                    let mut stack = ctx.data(|d| d.get_temp::<
                                        Vec<(Vec<f32>, [f32; EQ_BANDS], f32)>>(undo_id))
                                        .unwrap_or_default();
                                    stack.push((comp_snapshot(&params), auto_eq,
                                                params.output_gain.value()));
                                    if stack.len() > 20 { stack.remove(0); }
                                    ctx.data_mut(|d| d.insert_temp(undo_id, stack));
                                }
                                let on = !params.auto_on.value();
                            setter.begin_set_parameter(&params.auto_on);
                            setter.set_parameter(&params.auto_on, on);
                            setter.end_set_parameter(&params.auto_on);
                            if !on {
                                if let Ok(mut s) = shared.lock() {
                                    s.status = "AUTO off — manual control. Settings stay where they are.".into();
                                }
                            }
                        }
                    });
                    ui.label(egui::RichText::new(
                        "AUTO = learn from reference: EQ + compressors, then lock")
                        .color(VIOLET).size(11.0).strong())
                        .on_hover_text("Full-chain learn-then-lock: matches EQ to the reference and dials multiband + glue while the song plays, then locks and switches off. 'Auto match EQ only' below learns just the EQ.");
                    ui.horizontal(|ui| {
                        let learn_id = egui::Id::new("mr_learn_eq");
                        let learning = ctx.data(|d| d.get_temp::<bool>(learn_id))
                            .unwrap_or(false);
                        if engaged_button(ui,
                            if learning { "Auto match EQ only — learning…" } else { "Auto match EQ only" },
                            learning)
                            .on_hover_text("EQ only: learns the reference curve match, then you review Apply/Discard. The big AUTO switch learns EQ + multiband + glue together.")
                            .clicked() {
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_wizard_mode"),
                                              "eq".to_string());
                                d.insert_temp(egui::Id::new("mr_advisor_open"), false);
                                d.insert_temp(egui::Id::new("mr_manual_open"), false);
                                d.insert_temp(egui::Id::new("mr_wizard_step"), 0usize);
                            });
                        }
                        if reference.is_some()
                            && engaged_button(ui, "Remove reference", false).clicked() {
                            // Clear reference analysis/curve/A-B;
                            // settings (incl. auto EQ) stay.
                            if let Ok(mut sh) = shared.lock() {
                                sh.reference = None;
                                sh.status = "Reference removed. Settings stay.".into();
                            }
                            ctx.data_mut(|d| d.insert_temp(learn_id, false));
                            setter.begin_set_parameter(&params.ab_ref);
                            setter.set_parameter(&params.ab_ref, false);
                            setter.end_set_parameter(&params.ab_ref);
                        }
                    });
                    {
                        let done = ctx.data(|d| d.get_temp::<bool>(
                            egui::Id::new("mr_done_auto"))).unwrap_or(false);
                        if params.auto_on.value() || done {
                            progress_bar(ui, "AUTO (EQ + compressors)",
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
                    if let Some((name, _ref_curve, ref_lufs, _, _)) = &reference {
                        ui.label(egui::RichText::new(format!(
                            "Reference: {name} · {ref_lufs:.1} LUFS"))
                            .color(CYAN).size(11.0));
                    } else {
                        ui.label(egui::RichText::new(
                            "Load a reference track, play your song through, then flip AUTO on.")
                            .color(MUTED).size(11.0));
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
                            if engaged_button(ui, "◀", false).clicked() {
                                sel = (sel + EQ_BANDS - 1) % EQ_BANDS;
                            }
                            ui.label(egui::RichText::new(format!(
                                "Section {}", sel + 1))
                                .color(STAR).size(12.0).strong());
                            if engaged_button(ui, "▶", false).clicked() {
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
                            ui.label(egui::RichText::new(
                                "Click curve: move nearest band · Shift-drag: fine · scroll node: Q")
                                .color(MUTED).size(9.5));
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        knob(ui, setter, &params.eq_amount, "Amount", 64.0);
                        ui.separator();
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
                    "02 · Multiband Compressor", |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, setter, &params.mb_on, "");
                        let learn_id = egui::Id::new("mr_learn_mb");
                        let learning = ctx.data(|d| d.get_temp::<bool>(learn_id))
                            .unwrap_or(false);
                        if engaged_button(ui,
                            if learning { "Auto suggest learning…" } else { "Auto suggest" },
                            learning).clicked() {
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_wizard_mode"),
                                              "mb".to_string());
                                d.insert_temp(egui::Id::new("mr_advisor_open"), false);
                                d.insert_temp(egui::Id::new("mr_manual_open"), false);
                                d.insert_temp(egui::Id::new("mr_wizard_step"), 0usize);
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
                                progress_bar(ui, "AUTO",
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
                    "03 · Glue + Soft Clip", |ui| {
                    ui.horizontal(|ui| {
                        toggle(ui, setter, &params.bus_on, "Glue compressor");
                        let learn_id = egui::Id::new("mr_learn_glue");
                        let learning = ctx.data(|d| d.get_temp::<bool>(learn_id))
                            .unwrap_or(false);
                        if engaged_button(ui,
                            if learning { "Auto suggest learning…" } else { "Auto suggest" },
                            learning).clicked() {
                            ctx.data_mut(|d| {
                                d.insert_temp(egui::Id::new("mr_wizard_mode"),
                                              "glue".to_string());
                                d.insert_temp(egui::Id::new("mr_advisor_open"), false);
                                d.insert_temp(egui::Id::new("mr_manual_open"), false);
                                d.insert_temp(egui::Id::new("mr_wizard_step"), 0usize);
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
                                progress_bar(ui, "AUTO",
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
                    "05 · Room Corrector — Monitor Only", |ui| {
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
                                egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.5)));
                        }
                        painter.circle_filled(c, 23.0,
                            egui::Color32::from_rgb(30, 32, 35));
                        painter.circle_stroke(c, 23.0, egui::Stroke::new(2.5,
                            if on { VIOLET } else { MUTED.gamma_multiply(0.6) }));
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
                            if on { "● ENGAGED" } else { "OFF" },
                            egui::FontId::proportional(10.0),
                            if on { VIOLET } else { MUTED });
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
                                    flash_active(ctx, "mr_reinstall_flash", 3.0)).clicked()
                                && !ctx.data(|d| d.get_temp::<bool>(
                                    egui::Id::new("mr_reinstall_busy"))).unwrap_or(false) {
                                mark_flash(ctx, "mr_reinstall_flash");
                                ctx.data_mut(|d| d.insert_temp(
                                    egui::Id::new("mr_reinstall_busy"), true));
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

                // ---- Footer status bar (38): tidy, aligned ----
                ui.allocate_ui_at_rect(rect(lay.footer), |ui| {
                    let bar = ui.max_rect();
                    ui.painter().rect_filled(bar, 6.0, PANEL_BOT);
                    ui.painter().rect_stroke(bar, 6.0,
                        egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.35)),
                        egui::StrokeKind::Inside);
                    ui.horizontal_centered(|ui| {
                        ui.add_space(10.0);
                        // Mini input indicator (mirrors bridge light).
                        {
                            use crate::analysis::{classify_input, InputLevel};
                            let lvl = classify_input(InputLevel::JustRight,
                                live_input_peak_db, live_input_rms_db);
                            let (color, text) = match lvl {
                                InputLevel::TooHot => (PINK, "INPUT TOO HOT"),
                                InputLevel::TooQuiet => (AMBER, "INPUT TOO QUIET"),
                                InputLevel::JustRight => (GREEN, "INPUT JUST RIGHT"),
                                InputLevel::NoSignal => (MUTED, "INPUT —"),
                            };
                            let (dot, _) = ui.allocate_exact_size(
                                egui::vec2(16.0, 16.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 6.0, color);
                            ui.label(egui::RichText::new(text)
                                .color(color).size(11.0).strong());
                        }
                        ui.separator();
                        // Guardrail warnings (hard to make it sound bad):
                        let mut warn = String::new();
                        if input_peak_db > -1.0 {
                            warn = format!("⚠ Input is hot: peaks at {input_peak_db:.1} dB — turn down the mix bus ~{:.0} dB or use Trim input (wizard).",
                                (input_peak_db + 6.0).max(1.0));
                        } else if input_rms_db > -12.0 && input_rms_db < 0.0 {
                            warn = format!("⚠ Input loudness high (RMS {input_rms_db:.1} dB) — little headroom; consider trimming the mix bus.");
                        } else if analyzed && input_rms_db < -32.0 && input_rms_db > -69.0 {
                            warn = "⚠ Input is very quiet — raise the mix bus for best results.".into();
                        } else if mb_gr.iter().any(|g| *g < -6.0) || bus_gr < -6.0 {
                            warn = "⚠ Deep gain reduction — that's squashing; ease thresholds up.".into();
                        } else if params.clip_drive.value() > 6.0 {
                            warn = "⚠ Soft clip drive is high — listen for fizz/distortion.".into();
                        } else if params.ceiling.value() > -0.5 {
                            warn = "⚠ Ceiling above -0.5 dBTP risks inter-sample clipping on streaming.".into();
                        } else if (params.target_lufs.value() + 14.0).abs() > 4.0 {
                            warn = format!("⚠ Target {:.0} LUFS is far from streaming -14 — it'll be turned down/up there.",
                                params.target_lufs.value());
                        }
                        if !warn.is_empty() {
                            ui.label(egui::RichText::new(warn)
                                .color(PINK).size(11.5));
                            if !status.is_empty() { ui.separator(); }
                        }
                        if !status.is_empty() {
                            ui.label(egui::RichText::new(&status)
                                .color(CYAN).size(11.5));
                        }
                        // Right-aligned delivery reminder.
                        let right = format!("Spotify / DistroKid · {:.0} LUFS · {:.1} dBTP",
                            params.target_lufs.value(),
                            params.ceiling.value());
                        let w = right.len() as f32 * 6.2;
                        let avail = ui.available_width() - w - 10.0;
                        if avail > 0.0 { ui.add_space(avail); }
                        ui.label(egui::RichText::new(right)
                            .color(MUTED).size(11.0).monospace());
                    });
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        },
    )
}
