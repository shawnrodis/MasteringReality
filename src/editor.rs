//! Space-themed egui editor: deep-space dark, starfield, nebula metering.

use crate::analysis::{load_reference, suggest_comp, suggest_eq, EQ_BANDS, EQ_FREQS};
use crate::{updater, MasteringParams, Shared, VERSION};
use nih_plug::prelude::*;
use nih_plug_egui::{create_egui_editor, egui, widgets};
use std::sync::{Arc, Mutex};

const SPACE_BG: egui::Color32 = egui::Color32::from_rgb(7, 9, 22);
const PANEL: egui::Color32 = egui::Color32::from_rgb(16, 20, 42);
const NEBULA: egui::Color32 = egui::Color32::from_rgb(139, 92, 246);
const STAR: egui::Color32 = egui::Color32::from_rgb(199, 210, 254);
const CYAN: egui::Color32 = egui::Color32::from_rgb(56, 189, 248);
const PINK: egui::Color32 = egui::Color32::from_rgb(244, 114, 182);

fn starfield(ui: &egui::Ui) {
    let rect = ui.ctx().screen_rect();
    let painter = ui.ctx().layer_painter(egui::LayerId::background());
    painter.rect_filled(rect, 0.0, SPACE_BG);
    // Deterministic pseudo-random stars.
    let mut seed = 0x2545F491u32;
    for _ in 0..220 {
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let x = rect.left() + (seed % 10000) as f32 / 10000.0 * rect.width();
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let y = rect.top() + (seed % 10000) as f32 / 10000.0 * rect.height();
        let r = 0.6 + (seed % 10) as f32 / 8.0;
        painter.circle_filled(egui::pos2(x, y), r, STAR.gamma_multiply(0.55));
    }
    // Nebula glow blobs.
    for (fx, fy, color) in [(0.15, 0.1, NEBULA), (0.85, 0.25, PINK), (0.6, 0.9, CYAN)] {
        let center = egui::pos2(rect.left() + fx * rect.width(), rect.top() + fy * rect.height());
        for i in 0..6 {
            painter.circle_filled(center, 130.0 - i as f32 * 18.0,
                                  color.gamma_multiply(0.018));
        }
    }
}

fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(PANEL.gamma_multiply(0.92))
        .stroke(egui::Stroke::new(1.0, NEBULA.gamma_multiply(0.45)))
        .rounding(10.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new(title).color(STAR).strong().size(14.0));
            ui.separator();
            body(ui);
        });
    ui.add_space(8.0);
}

fn meter(ui: &mut egui::Ui, label: &str, value_db: f32, min: f32, max: f32, text: String) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).color(STAR).size(11.0));
        let frac = ((value_db - min) / (max - min)).clamp(0.0, 1.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(150.0, 10.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, egui::Color32::from_rgb(30, 34, 64));
        let mut fill = rect;
        fill.set_width(rect.width() * frac);
        let color = if frac > 0.92 { PINK } else if frac > 0.75 { NEBULA } else { CYAN };
        painter.rect_filled(fill, 3.0, color);
        ui.label(egui::RichText::new(text).color(STAR).size(11.0).monospace());
    });
}

pub fn create(
    params: Arc<MasteringParams>,
    shared: Arc<Mutex<Shared>>,
) -> Option<Box<dyn Editor>> {
    let editor_state = params.editor_state.clone();
    // Update check on every opening (standalone only).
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
            visuals.window_fill = PANEL;
            visuals.widgets.noninteractive.fg_stroke.color = STAR;
            visuals.selection.bg_fill = NEBULA;
            ctx.set_visuals(visuals);

            // Screenshot result handling.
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

            egui::CentralPanel::default().show(ctx, |ui| {
                starfield(ui);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("✦ MASTERING REALITY")
                            .color(STAR).strong().size(22.0));
                        ui.label(egui::RichText::new(format!("v{VERSION}"))
                            .color(CYAN).size(12.0));
                    });
                    ui.label(egui::RichText::new("Reference match · multiband · soft clip · true-peak limit · LUFS auto-target")
                        .color(STAR.gamma_multiply(0.7)).size(11.0));
                    ui.add_space(6.0);

                    let snap = {
                        let s = shared.lock().unwrap();
                        (s.momentary, s.short_term, s.integrated, s.true_peak,
                         s.limiter_gr, s.bus_gr, s.mb_gr, s.input_curve,
                         s.input_analyzed,
                         s.reference.as_ref().map(|r| (r.name.clone(), r.curve, r.integrated_lufs)),
                         s.auto_eq, s.status.clone(), s.update_status.clone(), s.standalone)
                    };
                    let (momentary, short_term, integrated, true_peak, lim_gr, bus_gr,
                         mb_gr, input_curve, analyzed, reference, auto_eq, status,
                         update_status, standalone) = snap;

                    // ---- Loudness ----
                    section(ui, "🛰 Loudness — Spotify / DistroKid", |ui| {
                        meter(ui, "Integrated", integrated, -40.0, -6.0,
                              format!("{integrated:.1} LUFS"));
                        meter(ui, "Short-term", short_term, -40.0, -6.0,
                              format!("{short_term:.1} LUFS"));
                        meter(ui, "Momentary", momentary, -40.0, -6.0,
                              format!("{momentary:.1} LUFS"));
                        meter(ui, "True peak", true_peak, -12.0, 0.0,
                              format!("{true_peak:.1} dBTP"));
                        ui.horizontal(|ui| {
                            ui.label("Target");
                            ui.add(widgets::ParamSlider::for_param(&params.target_lufs, setter));
                            if ui.button("Auto loudness").clicked() {
                                if integrated > -60.0 {
                                    let new_gain = (params.output_gain.value()
                                        + (params.target_lufs.value() - integrated))
                                        .clamp(-24.0, 24.0);
                                    setter.begin_set_parameter(&params.output_gain);
                                    setter.set_parameter(&params.output_gain, new_gain);
                                    setter.end_set_parameter(&params.output_gain);
                                }
                            }
                            if ui.button("Reset meters").clicked() {
                                if let Ok(mut s) = shared.lock() { s.reset_analysis = true; }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Output gain");
                            ui.add(widgets::ParamSlider::for_param(&params.output_gain, setter));
                            ui.label("Ceiling");
                            ui.add(widgets::ParamSlider::for_param(&params.ceiling, setter));
                        });
                        meter(ui, "Limiter GR", -lim_gr, 0.0, 12.0,
                              format!("{lim_gr:.1} dB"));
                    });

                    // ---- Reference match ----
                    section(ui, "🌌 Reference curve match", |ui| {
                        ui.horizontal(|ui| {
                            if ui.button("Load reference…").clicked() {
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
                            if ui.button("Auto match EQ").clicked() {
                                if let Some((_, ref_curve, _)) = &reference {
                                    if analyzed {
                                        let suggestion = suggest_eq(&input_curve, ref_curve);
                                        if let Ok(mut s) = shared.lock() {
                                            s.auto_eq = suggestion;
                                            s.status = "Auto EQ dialed in. Fine-tune per band below.".into();
                                        }
                                    } else if let Ok(mut s) = shared.lock() {
                                        s.status = "Play your song through once first so it can be analyzed.".into();
                                    }
                                } else if let Ok(mut s) = shared.lock() {
                                    s.status = "Load a reference track first.".into();
                                }
                            }
                            ui.add(widgets::ParamSlider::for_param(&params.ab_ref, setter));
                            ui.label("A/B reference (level-matched)");
                        });
                        if let Some((name, ref_curve, ref_lufs)) = &reference {
                            ui.label(egui::RichText::new(format!(
                                "Reference: {name} · {ref_lufs:.1} LUFS"))
                                .color(CYAN).size(11.0));
                            // Curve readout: input vs reference per band.
                            for i in 0..EQ_BANDS {
                                ui.label(egui::RichText::new(format!(
                                    "{:>6.0} Hz   you {:+.1}   ref {:+.1}   auto {:+.1} dB",
                                    EQ_FREQS[i], input_curve[i], ref_curve[i], auto_eq[i]))
                                    .color(STAR).size(11.0).monospace());
                            }
                        } else {
                            ui.label(egui::RichText::new(
                                "Load a reference (e.g. a Datalysium track), play your song through, then Auto match.")
                                .color(STAR.gamma_multiply(0.7)).size(11.0));
                        }
                        ui.horizontal(|ui| {
                            ui.label("Amount");
                            ui.add(widgets::ParamSlider::for_param(&params.eq_amount, setter));
                        });
                        let eq_params = [&params.eq1, &params.eq2, &params.eq3, &params.eq4,
                                         &params.eq5, &params.eq6, &params.eq7, &params.eq8];
                        for (i, p) in eq_params.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(format!("{:>6.0} Hz", EQ_FREQS[i]));
                                ui.add(widgets::ParamSlider::for_param(*p, setter));
                            });
                        }
                    });

                    // ---- Front end ----
                    section(ui, "☄ Front end", |ui| {
                        ui.horizontal(|ui| {
                            ui.add(widgets::ParamSlider::for_param(&params.hpf_on, setter));
                            ui.label("Low cut");
                            ui.add(widgets::ParamSlider::for_param(&params.hpf_freq, setter));
                        });
                        ui.horizontal(|ui| {
                            ui.add(widgets::ParamSlider::for_param(&params.lowpass_on, setter));
                            ui.label("Low-pass (GLow)");
                            ui.add(widgets::ParamSlider::for_param(&params.lowpass_freq, setter));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Resonance");
                            ui.add(widgets::ParamSlider::for_param(&params.lowpass_res, setter));
                            ui.label("Gain");
                            ui.add(widgets::ParamSlider::for_param(&params.lowpass_gain, setter));
                        });
                    });

                    // ---- Multiband ----
                    section(ui, "🪐 Multiband compressor", |ui| {
                        ui.horizontal(|ui| {
                            ui.add(widgets::ParamSlider::for_param(&params.mb_on, setter));
                            ui.label("On");
                            if ui.button("Auto suggest").clicked() {
                                // Suggestions use band stats via shared status;
                                // stats live in the audio thread, so use the
                                // input curve as a level proxy per band pair.
                                let pairs = [(input_curve[0], input_curve[1]),
                                             (input_curve[2], input_curve[3]),
                                             (input_curve[4], input_curve[5]),
                                             (input_curve[6], input_curve[7])];
                                let thr_params = [&params.mb1_thr, &params.mb2_thr,
                                                  &params.mb3_thr, &params.mb4_thr];
                                let ratio_params = [&params.mb1_ratio, &params.mb2_ratio,
                                                    &params.mb3_ratio, &params.mb4_ratio];
                                for band in 0..4 {
                                    let mut stats = crate::analysis::BandStats::default();
                                    stats.peak_db = -6.0 + pairs[band].0.max(pairs[band].1);
                                    stats.rms_db = stats.peak_db - 12.0;
                                    let (thr, ratio, _, _) = suggest_comp(&stats, band);
                                    setter.begin_set_parameter(thr_params[band]);
                                    setter.set_parameter(thr_params[band], thr);
                                    setter.end_set_parameter(thr_params[band]);
                                    setter.begin_set_parameter(ratio_params[band]);
                                    setter.set_parameter(ratio_params[band], ratio);
                                    setter.end_set_parameter(ratio_params[band]);
                                }
                                if let Ok(mut s) = shared.lock() {
                                    s.status = "Multiband settings suggested. Fine-tune below.".into();
                                }
                            }
                        });
                        let labels = ["Low", "Low-mid", "High-mid", "High"];
                        let thr_params = [&params.mb1_thr, &params.mb2_thr, &params.mb3_thr, &params.mb4_thr];
                        let ratio_params = [&params.mb1_ratio, &params.mb2_ratio, &params.mb3_ratio, &params.mb4_ratio];
                        for band in 0..4 {
                            ui.horizontal(|ui| {
                                ui.label(labels[band]);
                                ui.add(widgets::ParamSlider::for_param(thr_params[band], setter));
                                ui.add(widgets::ParamSlider::for_param(ratio_params[band], setter));
                            });
                            meter(ui, "  GR", -mb_gr[band], 0.0, 12.0,
                                  format!("{:.1} dB", mb_gr[band]));
                        }
                    });

                    // ---- Glue + clip ----
                    section(ui, "🌠 Glue bus + soft clip", |ui| {
                        ui.horizontal(|ui| {
                            ui.add(widgets::ParamSlider::for_param(&params.bus_on, setter));
                            ui.label("Glue compressor");
                            if ui.button("Auto suggest").clicked() {
                                let thr = (integrated + 2.0).clamp(-40.0, -6.0);
                                setter.begin_set_parameter(&params.bus_thr);
                                setter.set_parameter(&params.bus_thr, thr);
                                setter.end_set_parameter(&params.bus_thr);
                                setter.begin_set_parameter(&params.bus_ratio);
                                setter.set_parameter(&params.bus_ratio, 2.0);
                                setter.end_set_parameter(&params.bus_ratio);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Threshold");
                            ui.add(widgets::ParamSlider::for_param(&params.bus_thr, setter));
                            ui.label("Ratio");
                            ui.add(widgets::ParamSlider::for_param(&params.bus_ratio, setter));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Attack");
                            ui.add(widgets::ParamSlider::for_param(&params.bus_attack, setter));
                            ui.label("Release");
                            ui.add(widgets::ParamSlider::for_param(&params.bus_release, setter));
                        });
                        meter(ui, "Glue GR", -bus_gr, 0.0, 12.0, format!("{bus_gr:.1} dB"));
                        ui.horizontal(|ui| {
                            ui.label("Soft clip drive");
                            ui.add(widgets::ParamSlider::for_param(&params.clip_drive, setter));
                        });
                    });

                    // ---- Room ----
                    section(ui, "🔭 Room resonance corrector — MONITOR ONLY", |ui| {
                        ui.label(egui::RichText::new(
                            "Corrects your room while you mix/master. Auto-bypassed during offline render — never prints.")
                            .color(PINK).size(11.0));
                        ui.horizontal(|ui| {
                            ui.add(widgets::ParamSlider::for_param(&params.room_on, setter));
                            ui.label("On");
                            ui.label("Freq");
                            ui.add(widgets::ParamSlider::for_param(&params.room_freq, setter));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Gain");
                            ui.add(widgets::ParamSlider::for_param(&params.room_gain, setter));
                            ui.label("Q");
                            ui.add(widgets::ParamSlider::for_param(&params.room_q, setter));
                        });
                    });

                    // ---- App (standalone) ----
                    if standalone {
                        section(ui, "🚀 App", |ui| {
                            if !update_status.is_empty() {
                                ui.label(egui::RichText::new(&update_status).color(CYAN).size(11.0));
                            }
                            ui.horizontal(|ui| {
                                if ui.button("Check for updates").clicked() {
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
                                if ui.button("Reinstall / patch").clicked() {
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
                                if ui.button("Screenshot").clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                                }
                            });
                        });
                    }

                    if !status.is_empty() {
                        ui.label(egui::RichText::new(&status).color(CYAN).size(11.0));
                    }
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        },
    )
}
