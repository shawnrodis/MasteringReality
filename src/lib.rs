//! Mastering Reality — all-in-one mastering plugin.
//! Chain: HPF -> low-pass -> reference-match EQ -> multiband comp ->
//! glue bus comp -> soft clip -> true-peak limiter -> loudness gain ->
//! room correction (monitor only, auto-bypassed on offline render).

mod analysis;
mod delta;
pub mod diag;
mod dsp;
mod editor;
mod layout;
mod presets;
mod loudness;
mod updater;

use analysis::{BandStats, ReferenceInfo, Spectrum, EQ_BANDS, EQ_FREQS, EQ_QS};
use dsp::{soft_clip_prepared, Compressor, Limiter, StereoBiquad};
use loudness::Loudness;
use nih_plug::prelude::*;
use std::sync::{Arc, Mutex};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Standalone entry guard: if the previous update crashed on
/// its first launch, launch the rollback install and return
/// true so the caller exits for the helper. The VST3 never
/// runs this (standalone env marker is exact).
pub fn first_launch_guard() -> bool {
    updater::first_launch_guard(VERSION)
}

pub struct Shared {
    pub momentary: f32,
    pub short_term: f32,
    pub integrated: f32,
    /// Last-10s loudness (post-chain), for auto-loudness trim.
    pub recent_lufs: f32,
    pub true_peak: f32,
    pub limiter_gr: f32,
    pub bus_gr: f32,
    pub mb_gr: [f32; 4],
    pub input_curve: [f32; EQ_BANDS],
    /// Live spectrum analyzer bins (dB), display only.
    pub live_spectrum: [f32; 64],
    pub live_modes: [[f32; 64]; 5],
    pub input_analyzed: bool,
    /// Per-multiband input dynamics (rms_db, peak_db), published live.
    pub input_band_dynamics: [(f32, f32); 4],
    pub reference: Option<Arc<ReferenceInfo>>,
    pub auto_eq: [f32; EQ_BANDS],
    pub status: String,
    pub reset_analysis: bool,
    pub update_status: String,
    /// Set while an update is staged (audio playing) or an
    /// install failed (standalone only): drives the Update
    /// now / Dismiss / Manual row in the App section. Updates
    /// otherwise install automatically with no button press.
    pub update_available: Option<updater::ReleaseInfo>,
    /// An update check/install thread is running; buttons guard
    /// on this so double-clicks cannot start two installs.
    pub update_busy: bool,
    /// A verified update is staged and deferred (audio playing
    /// / fullscreen): not terminal, so Check/Reinstall stay
    /// locked while Update now remains the force path.
    pub update_staged: bool,
    /// Diagnostics status line: when the last update check
    /// ran (ET) and what it found.
    pub update_last_check: String,
    pub update_last_result: String,
    /// Dismissible changelog note after an update: the
    /// previous version, shown once on the next opening.
    pub changelog_note: Option<String>,
    /// The automatic update thread (opening check, then
    /// periodic while open) starts once per app opening, even
    /// if the editor is recreated within the session.
    pub update_check_started: bool,
    pub standalone: bool,
    /// Ollama advisor (optional, off by default): answer text + busy.
    /// Host is in offline render/bounce: learning freezes.
    pub offline: bool,
    /// Pre-chain input assessment (raw, before input trim).
    pub input_peak_db: f32,
    /// Live (decaying) input peak/RMS for the traffic-light indicator.
    pub live_input_peak_db: f32,
    pub live_input_rms_db: f32,
    /// Stereo phase correlation -1..+1 (post-chain).
    pub correlation: f32,
    pub input_rms_db: f32,
    pub advisor_answer: String,
    pub advisor_busy: bool,
    /// Installed Ollama models from /api/tags (advisor picker).
    /// State: 0 = not checked, 1 = checking, 2 = checked.
    pub advisor_models: Vec<String>,
    pub advisor_models_state: u8,
}

impl Default for Shared {
    fn default() -> Self {
        // Silence reads -70 (empty meters, "--" readouts), never 0.0.
        Self {
            momentary: -70.0, short_term: -70.0, integrated: -70.0,
            recent_lufs: -70.0,
            true_peak: -70.0, limiter_gr: 0.0, bus_gr: 0.0,
            mb_gr: [0.0; 4], input_curve: [0.0; EQ_BANDS],
            live_spectrum: [-70.0; 64], live_modes: [[-70.0; 64]; 5],
            input_analyzed: false, input_band_dynamics: [(-70.0, -70.0); 4],
            reference: None, auto_eq: [0.0; EQ_BANDS], status: String::new(),
            reset_analysis: false, update_status: String::new(),
            update_available: None, update_busy: false, update_staged: false,
            update_last_check: String::new(),
            update_last_result: String::new(),
            changelog_note: None,
            update_check_started: false, standalone: false,
            offline: false, input_peak_db: -70.0, live_input_peak_db: -70.0,
            live_input_rms_db: -70.0, correlation: 1.0, input_rms_db: -70.0,
            advisor_answer: String::new(), advisor_busy: false,
            advisor_models: Vec::new(), advisor_models_state: 0,
        }
    }
}

#[derive(Params)]
pub struct MasteringParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<nih_plug_egui::EguiState>,
    #[id = "hpf_freq"]
    pub hpf_freq: FloatParam,
    #[id = "hpf_on"]
    pub hpf_on: BoolParam,
    #[id = "lowpass_freq"]
    pub lowpass_freq: FloatParam,
    #[id = "lowpass_on"]
    pub lowpass_on: BoolParam,
    #[id = "lowpass_res"]
    pub lowpass_res: FloatParam,
    #[id = "lowpass_gain"]
    pub lowpass_gain: FloatParam,
    #[id = "input_trim"] pub input_trim: FloatParam,
    #[id = "eq_amount"]
    pub eq_amount: FloatParam,
    #[id = "eq1"] pub eq1: FloatParam,
    #[id = "eq2"] pub eq2: FloatParam,
    #[id = "eq3"] pub eq3: FloatParam,
    #[id = "eq4"] pub eq4: FloatParam,
    #[id = "eq5"] pub eq5: FloatParam,
    #[id = "eq6"] pub eq6: FloatParam,
    #[id = "eq7"] pub eq7: FloatParam,
    #[id = "eq8"] pub eq8: FloatParam,
    // True parametric EQ: per-band frequency + Q (draggable nodes).
    #[id = "eqf1"] pub eqf1: FloatParam, #[id = "eqf2"] pub eqf2: FloatParam,
    #[id = "eqf3"] pub eqf3: FloatParam, #[id = "eqf4"] pub eqf4: FloatParam,
    #[id = "eqf5"] pub eqf5: FloatParam, #[id = "eqf6"] pub eqf6: FloatParam,
    #[id = "eqf7"] pub eqf7: FloatParam, #[id = "eqf8"] pub eqf8: FloatParam,
    #[id = "eqq1"] pub eqq1: FloatParam, #[id = "eqq2"] pub eqq2: FloatParam,
    #[id = "eqq3"] pub eqq3: FloatParam, #[id = "eqq4"] pub eqq4: FloatParam,
    #[id = "eqq5"] pub eqq5: FloatParam, #[id = "eqq6"] pub eqq6: FloatParam,
    #[id = "eqq7"] pub eqq7: FloatParam, #[id = "eqq8"] pub eqq8: FloatParam,
    #[id = "mono_check"] pub mono_check: BoolParam,
    /// Analyzer mode: 0 Off, 1 L+R sum (default), 2 L/R, 3 S/M.
    #[id = "analyzer_mode"] pub analyzer_mode: FloatParam,
    // Per-band filter type: 0 bell, 1 low shelf, 2 high shelf.
    #[id = "eqt1"] pub eqt1: FloatParam, #[id = "eqt2"] pub eqt2: FloatParam,
    #[id = "eqt3"] pub eqt3: FloatParam, #[id = "eqt4"] pub eqt4: FloatParam,
    #[id = "eqt5"] pub eqt5: FloatParam, #[id = "eqt6"] pub eqt6: FloatParam,
    #[id = "eqt7"] pub eqt7: FloatParam, #[id = "eqt8"] pub eqt8: FloatParam,
    #[id = "mb_on"] pub mb_on: BoolParam,
    #[id = "mb1_thr"] pub mb1_thr: FloatParam,
    #[id = "mb1_ratio"] pub mb1_ratio: FloatParam,
    #[id = "mb2_thr"] pub mb2_thr: FloatParam,
    #[id = "mb2_ratio"] pub mb2_ratio: FloatParam,
    #[id = "mb3_thr"] pub mb3_thr: FloatParam,
    #[id = "mb3_ratio"] pub mb3_ratio: FloatParam,
    #[id = "mb4_thr"] pub mb4_thr: FloatParam,
    #[id = "mb4_ratio"] pub mb4_ratio: FloatParam,
    #[id = "mb1_makeup"] pub mb1_makeup: FloatParam,
    #[id = "mb2_makeup"] pub mb2_makeup: FloatParam,
    #[id = "mb3_makeup"] pub mb3_makeup: FloatParam,
    #[id = "mb4_makeup"] pub mb4_makeup: FloatParam,
    #[id = "bus_makeup"] pub bus_makeup: FloatParam,
    #[id = "bus_on"] pub bus_on: BoolParam,
    #[id = "bus_thr"] pub bus_thr: FloatParam,
    #[id = "bus_ratio"] pub bus_ratio: FloatParam,
    #[id = "bus_attack"] pub bus_attack: FloatParam,
    #[id = "bus_release"] pub bus_release: FloatParam,
    #[id = "clip_drive"] pub clip_drive: FloatParam,
    #[id = "ceiling"] pub ceiling: FloatParam,
    #[id = "target_lufs"] pub target_lufs: FloatParam,
    #[id = "output_gain"] pub output_gain: FloatParam,
    #[id = "room_on"] pub room_on: BoolParam,
    #[id = "room_freq"] pub room_freq: FloatParam,
    #[id = "room_gain"] pub room_gain: FloatParam,
    #[id = "room_q"] pub room_q: FloatParam,
    #[id = "ab_ref"] pub ab_ref: BoolParam,
    /// One AUTO switch: reference EQ match + multiband/glue suggest,
    /// kept updated while on (Shawn, 2026-12-16).
    #[id = "auto_on"] pub auto_on: BoolParam,
    #[id = "auto_loudness_on"] pub auto_loudness_on: BoolParam,
    /// Soft clip to reach target (Shawn, 2026-12-27, like
    /// Leveling Reality): during Auto Loudness learning, when
    /// the limiter ceiling is what keeps loudness below target,
    /// raise soft-clip drive instead of only output gain.
    /// Default OFF — powerful/aggressive features stay opt-in.
    #[id = "soft_clip_target"] pub soft_clip_target: BoolParam,
    // Dynamic EQ per band: threshold + range (range 0 = off).
    #[id = "dyn1_thr"] pub dyn1_thr: FloatParam, #[id = "dyn1_rng"] pub dyn1_rng: FloatParam,
    #[id = "dyn2_thr"] pub dyn2_thr: FloatParam, #[id = "dyn2_rng"] pub dyn2_rng: FloatParam,
    #[id = "dyn3_thr"] pub dyn3_thr: FloatParam, #[id = "dyn3_rng"] pub dyn3_rng: FloatParam,
    #[id = "dyn4_thr"] pub dyn4_thr: FloatParam, #[id = "dyn4_rng"] pub dyn4_rng: FloatParam,
    #[id = "dyn5_thr"] pub dyn5_thr: FloatParam, #[id = "dyn5_rng"] pub dyn5_rng: FloatParam,
    #[id = "dyn6_thr"] pub dyn6_thr: FloatParam, #[id = "dyn6_rng"] pub dyn6_rng: FloatParam,
    #[id = "dyn7_thr"] pub dyn7_thr: FloatParam, #[id = "dyn7_rng"] pub dyn7_rng: FloatParam,
    #[id = "dyn8_thr"] pub dyn8_thr: FloatParam, #[id = "dyn8_rng"] pub dyn8_rng: FloatParam,
    /// Codec preview (monitor only, auto-bypass offline).
    #[id = "codec_on"] pub codec_on: BoolParam,
}

fn db_param(name: &'static str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Linear { min, max })
        .with_unit(" dB")
        .with_value_to_string(formatters::v2s_f32_rounded(1))
}
fn hz_param(name: &'static str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed { min, max, factor: FloatRange::skew_factor(-2.0) })
        .with_unit(" Hz")
        .with_value_to_string(formatters::v2s_f32_rounded(0))
}

impl Default for MasteringParams {
    fn default() -> Self {
        Self {
            editor_state: nih_plug_egui::EguiState::from_size(1380, 900),
            hpf_freq: hz_param("Low cut", 30.0, 10.0, 120.0),
            hpf_on: BoolParam::new("Low cut on", true),
            // GLow replacement: low-pass, default open (his "All Pass" preset)
            lowpass_freq: hz_param("Low-pass freq", 20000.0, 1000.0, 22000.0),
            lowpass_on: BoolParam::new("Low-pass on", true),
            // GLow controls: Gain, Cut Off, Resonance (gvst.uk)
            lowpass_res: FloatParam::new("Low-pass resonance", 0.707, FloatRange::Linear { min: 0.5, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            lowpass_gain: db_param("Low-pass gain", 0.0, -12.0, 12.0),
            input_trim: db_param("Input trim", 0.0, -24.0, 12.0),
            eq_amount: FloatParam::new("Match amount", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0)),
            eq1: db_param("EQ 60 Hz", 0.0, -12.0, 12.0),
            eq2: db_param("EQ 150 Hz", 0.0, -12.0, 12.0),
            eq3: db_param("EQ 400 Hz", 0.0, -12.0, 12.0),
            eq4: db_param("EQ 1 kHz", 0.0, -12.0, 12.0),
            eq5: db_param("EQ 2.5 kHz", 0.0, -12.0, 12.0),
            eq6: db_param("EQ 5 kHz", 0.0, -12.0, 12.0),
            eq7: db_param("EQ 8 kHz", 0.0, -12.0, 12.0),
            eq8: db_param("EQ 12 kHz", 0.0, -12.0, 12.0),
            eqf1: hz_param("EQ1 freq", 60.0, 25.0, 300.0),
            eqf2: hz_param("EQ2 freq", 150.0, 60.0, 600.0),
            eqf3: hz_param("EQ3 freq", 400.0, 150.0, 1500.0),
            eqf4: hz_param("EQ4 freq", 1000.0, 400.0, 4000.0),
            eqf5: hz_param("EQ5 freq", 2500.0, 1000.0, 8000.0),
            eqf6: hz_param("EQ6 freq", 5000.0, 2000.0, 12000.0),
            eqf7: hz_param("EQ7 freq", 8000.0, 3000.0, 16000.0),
            eqf8: hz_param("EQ8 freq", 12000.0, 5000.0, 18000.0),
            eqq1: FloatParam::new("EQ1 Q", 0.7, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq2: FloatParam::new("EQ2 Q", 0.9, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq3: FloatParam::new("EQ3 Q", 1.0, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq4: FloatParam::new("EQ4 Q", 1.0, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq5: FloatParam::new("EQ5 Q", 1.0, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq6: FloatParam::new("EQ6 Q", 1.1, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq7: FloatParam::new("EQ7 Q", 1.1, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            eqq8: FloatParam::new("EQ8 Q", 0.7, FloatRange::Linear { min: 0.4, max: 8.0 }).with_value_to_string(formatters::v2s_f32_rounded(2)),
            mono_check: BoolParam::new("Mono check", false),
            analyzer_mode: FloatParam::new("Analyzer mode", 1.0,
                FloatRange::Linear { min: 0.0, max: 3.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt1: FloatParam::new("EQ1 type", 1.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt2: FloatParam::new("EQ2 type", 0.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt3: FloatParam::new("EQ3 type", 0.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt4: FloatParam::new("EQ4 type", 0.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt5: FloatParam::new("EQ5 type", 0.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt6: FloatParam::new("EQ6 type", 0.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt7: FloatParam::new("EQ7 type", 0.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            eqt8: FloatParam::new("EQ8 type", 2.0, FloatRange::Linear { min: 0.0, max: 2.0 }).with_value_to_string(formatters::v2s_f32_rounded(0)),
            mb_on: BoolParam::new("Multiband on", true),
            mb1_thr: db_param("Low thr", -18.0, -48.0, 0.0),
            mb1_ratio: FloatParam::new("Low ratio", 2.0, FloatRange::Linear { min: 1.0, max: 10.0 }).with_unit(":1").with_value_to_string(formatters::v2s_f32_rounded(1)),
            mb2_thr: db_param("Low-mid thr", -18.0, -48.0, 0.0),
            mb2_ratio: FloatParam::new("Low-mid ratio", 2.0, FloatRange::Linear { min: 1.0, max: 10.0 }).with_unit(":1").with_value_to_string(formatters::v2s_f32_rounded(1)),
            mb3_thr: db_param("High-mid thr", -18.0, -48.0, 0.0),
            mb3_ratio: FloatParam::new("High-mid ratio", 2.0, FloatRange::Linear { min: 1.0, max: 10.0 }).with_unit(":1").with_value_to_string(formatters::v2s_f32_rounded(1)),
            mb4_thr: db_param("High thr", -18.0, -48.0, 0.0),
            mb4_ratio: FloatParam::new("High ratio", 2.0, FloatRange::Linear { min: 1.0, max: 10.0 }).with_unit(":1").with_value_to_string(formatters::v2s_f32_rounded(1)),
            mb1_makeup: db_param("Low makeup", 0.0, 0.0, 12.0),
            mb2_makeup: db_param("Low-mid makeup", 0.0, 0.0, 12.0),
            mb3_makeup: db_param("High-mid makeup", 0.0, 0.0, 12.0),
            mb4_makeup: db_param("High makeup", 0.0, 0.0, 12.0),
            bus_makeup: db_param("Glue makeup", 0.0, 0.0, 12.0),
            bus_on: BoolParam::new("Glue on", true),
            bus_thr: db_param("Glue thr", -16.0, -48.0, 0.0),
            bus_ratio: FloatParam::new("Glue ratio", 2.0, FloatRange::Linear { min: 1.0, max: 10.0 }).with_unit(":1").with_value_to_string(formatters::v2s_f32_rounded(1)),
            bus_attack: FloatParam::new("Glue attack", 30.0, FloatRange::Skewed { min: 0.1, max: 100.0, factor: FloatRange::skew_factor(-1.5) }).with_unit(" ms").with_value_to_string(formatters::v2s_f32_rounded(1)),
            bus_release: FloatParam::new("Glue release", 200.0, FloatRange::Skewed { min: 10.0, max: 1000.0, factor: FloatRange::skew_factor(-1.5) }).with_unit(" ms").with_value_to_string(formatters::v2s_f32_rounded(0)),
            clip_drive: db_param("Soft clip drive", 0.0, 0.0, 12.0),
            ceiling: db_param("Ceiling", -1.0, -6.0, 0.0),
            target_lufs: FloatParam::new("Target LUFS", -14.0, FloatRange::Linear { min: -23.0, max: -6.0 })
                .with_unit(" LUFS")
                .with_value_to_string(formatters::v2s_f32_rounded(0)), // whole numbers only (Shawn)
            output_gain: db_param("Output gain", 0.0, -24.0, 24.0),
            room_on: BoolParam::new("Room correction on", false), // off by default (Shawn)
            room_freq: hz_param("Room notch freq", 120.0, 40.0, 400.0),
            room_gain: db_param("Room notch gain", -15.0, -24.0, 0.0),
            room_q: FloatParam::new("Room notch Q", 10.0, FloatRange::Linear { min: 1.0, max: 20.0 }).with_value_to_string(formatters::v2s_f32_rounded(1)),
            ab_ref: BoolParam::new("A/B reference", false),
            auto_on: BoolParam::new("Auto", false),
            auto_loudness_on: BoolParam::new("Auto loudness", false),
            soft_clip_target: BoolParam::new("Soft clip to reach target", false),
            dyn1_thr: db_param("Dyn1 thr", -24.0, -48.0, 0.0), dyn1_rng: db_param("Dyn1 range", 0.0, -12.0, 12.0),
            dyn2_thr: db_param("Dyn2 thr", -24.0, -48.0, 0.0), dyn2_rng: db_param("Dyn2 range", 0.0, -12.0, 12.0),
            dyn3_thr: db_param("Dyn3 thr", -24.0, -48.0, 0.0), dyn3_rng: db_param("Dyn3 range", 0.0, -12.0, 12.0),
            dyn4_thr: db_param("Dyn4 thr", -24.0, -48.0, 0.0), dyn4_rng: db_param("Dyn4 range", 0.0, -12.0, 12.0),
            dyn5_thr: db_param("Dyn5 thr", -24.0, -48.0, 0.0), dyn5_rng: db_param("Dyn5 range", 0.0, -12.0, 12.0),
            dyn6_thr: db_param("Dyn6 thr", -24.0, -48.0, 0.0), dyn6_rng: db_param("Dyn6 range", 0.0, -12.0, 12.0),
            dyn7_thr: db_param("Dyn7 thr", -24.0, -48.0, 0.0), dyn7_rng: db_param("Dyn7 range", 0.0, -12.0, 12.0),
            dyn8_thr: db_param("Dyn8 thr", -24.0, -48.0, 0.0), dyn8_rng: db_param("Dyn8 range", 0.0, -12.0, 12.0),
            codec_on: BoolParam::new("Codec preview", false),
        }
    }
}

impl MasteringParams {
    pub fn eq_gains(&self) -> [f32; EQ_BANDS] {
        [self.eq1.value(), self.eq2.value(), self.eq3.value(), self.eq4.value(),
         self.eq5.value(), self.eq6.value(), self.eq7.value(), self.eq8.value()]
    }
    pub fn eq_freqs(&self) -> [f32; EQ_BANDS] {
        [self.eqf1.value(), self.eqf2.value(), self.eqf3.value(), self.eqf4.value(),
         self.eqf5.value(), self.eqf6.value(), self.eqf7.value(), self.eqf8.value()]
    }
    pub fn eq_qs(&self) -> [f32; EQ_BANDS] {
        [self.eqq1.value(), self.eqq2.value(), self.eqq3.value(), self.eqq4.value(),
         self.eqq5.value(), self.eqq6.value(), self.eqq7.value(), self.eqq8.value()]
    }
    pub fn eq_types(&self) -> [i32; EQ_BANDS] {
        [self.eqt1.value(), self.eqt2.value(), self.eqt3.value(), self.eqt4.value(),
         self.eqt5.value(), self.eqt6.value(), self.eqt7.value(), self.eqt8.value()]
            .map(|v| v.round() as i32)
    }
    pub fn dyn_params(&self) -> [(f32, f32); EQ_BANDS] {
        [(self.dyn1_thr.value(), self.dyn1_rng.value()),
         (self.dyn2_thr.value(), self.dyn2_rng.value()),
         (self.dyn3_thr.value(), self.dyn3_rng.value()),
         (self.dyn4_thr.value(), self.dyn4_rng.value()),
         (self.dyn5_thr.value(), self.dyn5_rng.value()),
         (self.dyn6_thr.value(), self.dyn6_rng.value()),
         (self.dyn7_thr.value(), self.dyn7_rng.value()),
         (self.dyn8_thr.value(), self.dyn8_rng.value())]
    }
    pub fn mb_makeup(&self) -> [f32; 4] {
        [self.mb1_makeup.value(), self.mb2_makeup.value(),
         self.mb3_makeup.value(), self.mb4_makeup.value()]
    }
    pub fn mb_params(&self) -> [(f32, f32); 4] {
        [(self.mb1_thr.value(), self.mb1_ratio.value()),
         (self.mb2_thr.value(), self.mb2_ratio.value()),
         (self.mb3_thr.value(), self.mb3_ratio.value()),
         (self.mb4_thr.value(), self.mb4_ratio.value())]
    }
}

/// Dynamic EQ offset: range scaled by how far the band level
/// sits above threshold (full range at +12 dB over). Range 0 = off.
pub fn dynamic_eq_offset(band_db: f32, thr: f32, range: f32) -> f32 {
    if !band_db.is_finite() || !thr.is_finite() || !range.is_finite() {
        return 0.0;
    }
    range.clamp(-12.0, 12.0)
        * ((band_db - thr) / 12.0).clamp(0.0, 1.0)
}

const MB_ATTACK: [f32; 4] = [30.0, 15.0, 8.0, 3.0];
const MB_RELEASE: [f32; 4] = [250.0, 180.0, 140.0, 100.0];
const MB_CROSS: [f32; 3] = [120.0, 800.0, 4000.0];

pub struct MasteringReality {
    params: Arc<MasteringParams>,
    shared: Arc<Mutex<Shared>>,
    sr: f32,
    hpf: StereoBiquad,
    lowpass: [StereoBiquad; 2],
    eq: [StereoBiquad; EQ_BANDS],
    // multiband crossovers: per band a chain of stereo biquads
    mb_filters: Vec<Vec<StereoBiquad>>,
    mb_comp: [Compressor; 4],
    mb_stats: [BandStats; 4],
    bus_comp: Compressor,
    limiter: Limiter,
    loudness: Loudness,
    spectrum: Spectrum,
    ref_pos: usize,
    room_notch: StereoBiquad,
    /// (sr, freq, q, gain) bits the room notch coefficients were
    /// last built for; unchanged params skip the trig rebuild
    /// every block.
    room_coeff_key: Option<(u32, u32, u32, u32)>,
    offline: bool,
    // Input/live peaks tracked in the linear domain, converted
    // to dB once per block when publishing (was a log10 per
    // sample). Published values keep the old -70 floor.
    input_peak_lin: f32,
    live_peak_lin: f32,
    live_rms_sq: f64,
    corr_acc: [f64; 3],
    input_rms_acc: f64,
    input_rms_n: u64,
    coeff_counter: usize,
    /// Sample rate the multiband crossovers were built for;
    /// they only rebuild when it changes (fixed frequencies),
    /// instead of allocating a fresh filter bank every
    /// 512 samples and discarding it to preserve state.
    mb_sr: f32,
    /// Last host block size seen by process(); a change is
    /// reported through the diagnostics ring (no IO/locking/
    /// allocation on the audio thread).
    last_block: usize,
    /// 30 s diagnostics summary counters (audio thread only
    /// counts; one ring push per window, never per block).
    diag_frames: u64,
    diag_ceiling_frames: u64,
    diag_clip_frames: u64,
    diag_over_frames: u64,
    diag_nonfinite_frames: u64,
    dyn_smooth: [f32; EQ_BANDS],
    codec_lp: [f32; 2],
    /// Last A/B reference playback state read from Shared
    /// (samples + loudness-match gain). The audio thread only
    /// ever try_locks Shared; on contention it replays this
    /// cached state for that block instead of blocking.
    ref_cache: Option<(Arc<Vec<[f32; 2]>>, f32)>,
}

/// A/B reference state for one audio block, RT-safe: try_lock
/// only, never blocks the audio thread on the UI and never
/// panics on a poisoned lock. Contended behaviour is defined:
/// the last successfully read reference (samples + gain) keeps
/// playing for that block; if none was ever read (or A/B was
/// off, which clears the cache), the block plays the processed
/// chain instead. The next uncontended block refreshes the
/// cache, so a newly loaded/removed reference or a gain change
/// lands within a block of the UI letting go.
fn ab_playback(
    shared: &Mutex<Shared>,
    on: bool,
    cache: &mut Option<(Arc<Vec<[f32; 2]>>, f32)>,
) -> Option<(Arc<Vec<[f32; 2]>>, f32)> {
    if !on {
        *cache = None;
        return None;
    }
    match shared.try_lock() {
        Ok(s) => match &s.reference {
            Some(r) => {
                let gain_db = s.integrated - r.integrated_lufs;
                let state = (
                    r.samples.clone(),
                    10f32.powf(gain_db.clamp(-24.0, 24.0) / 20.0),
                );
                *cache = Some(state.clone());
                Some(state)
            }
            None => {
                *cache = None;
                None
            }
        },
        Err(_) => cache.clone(),
    }
}

impl Default for MasteringReality {
    fn default() -> Self {
        Self {
            params: Arc::new(MasteringParams::default()),
            shared: Arc::new(Mutex::new(Shared {
                standalone: updater::is_standalone(),
                ..Default::default()
            })),
            sr: 48000.0,
            hpf: StereoBiquad::new(),
            lowpass: [StereoBiquad::new(), StereoBiquad::new()],
            eq: [StereoBiquad::new(); EQ_BANDS],
            mb_filters: vec![vec![], vec![], vec![], vec![]],
            mb_comp: [Compressor::new(), Compressor::new(), Compressor::new(), Compressor::new()],
            mb_stats: [BandStats::default(); 4],
            bus_comp: Compressor::new(),
            limiter: Limiter::new(),
            loudness: Loudness::new(),
            spectrum: Spectrum::new(),
            ref_pos: 0,
            room_notch: StereoBiquad::new(), room_coeff_key: None,
            offline: false, input_peak_lin: 0.0, live_peak_lin: 0.0,
            live_rms_sq: 0.0, corr_acc: [0.0; 3],
            input_rms_acc: 0.0, input_rms_n: 0,
            coeff_counter: 0, mb_sr: 0.0,
            last_block: 0,
            diag_frames: 0, diag_ceiling_frames: 0, diag_clip_frames: 0,
            diag_over_frames: 0, diag_nonfinite_frames: 0,
            dyn_smooth: [0.0; EQ_BANDS],
            codec_lp: [0.0; 2],
            ref_cache: None,
        }
    }
}

impl MasteringReality {
    fn update_coeffs(&mut self) {
        let sr = self.sr;
        // try_lock, never block the audio thread on the UI:
        // on contention this refresh is skipped and retried
        // at the next 512-sample boundary.
        let (auto, amount, curve, rms_db) = match self.shared.try_lock() {
            Ok(s) => (s.auto_eq, self.params.eq_amount.value(),
                      s.input_curve, s.input_rms_db),
            Err(_) => return,
        };
        let p = &self.params;
        // Stereo pairs share coefficients: compute channel 0,
        // copy to channel 1 (state untouched) instead of redoing
        // the trig. Exact same coefficients.
        self.hpf.0[0].highpass(sr, p.hpf_freq.value(), 0.707);
        let coeffs = self.hpf.0[0];
        self.hpf.0[1].copy_coeffs_from(&coeffs);
        for stage in &mut self.lowpass {
            stage.0[0].lowpass(sr, p.lowpass_freq.value(), p.lowpass_res.value());
            let coeffs = stage.0[0];
            stage.0[1].copy_coeffs_from(&coeffs);
        }
        let fine = p.eq_gains();
        // Dynamic EQ: band level approx = input RMS + curve shape.
        let dynp = p.dyn_params();
        for i in 0..EQ_BANDS {
            let target = dynamic_eq_offset(
                rms_db + curve[i], dynp[i].0, dynp[i].1);
            self.dyn_smooth[i] += (target - self.dyn_smooth[i]) * 0.2;
        }
        let (freqs, qs, types) = (p.eq_freqs(), p.eq_qs(), p.eq_types());
        for i in 0..EQ_BANDS {
            let gain = fine[i] + auto[i] * amount + self.dyn_smooth[i];
            match types[i] {
                1 => self.eq[i].0[0].lowshelf(sr, freqs[i], qs[i], gain),
                2 => self.eq[i].0[0].highshelf(sr, freqs[i], qs[i], gain),
                _ => self.eq[i].0[0].peaking(sr, freqs[i], qs[i], gain),
            }
            let coeffs = self.eq[i].0[0];
            self.eq[i].0[1].copy_coeffs_from(&coeffs);
        }
        // Multiband crossovers (2nd-order Butterworth pairs,
        // fixed frequencies): rebuild only on a sample-rate
        // change, preserving filter state otherwise.
        if self.mb_sr == sr
            && self.mb_filters.iter().all(|v| !v.is_empty()) {
            return;
        }
        self.mb_sr = sr;
        let q = 0.707;
        let mut mk = |kind: u8, freq: f32| {
            let mut s = StereoBiquad::new();
            for b in &mut s.0 {
                if kind == 0 { b.lowpass(sr, freq, q); } else { b.highpass(sr, freq, q); }
            }
            s
        };
        self.mb_filters = vec![
            vec![mk(0, MB_CROSS[0]), mk(0, MB_CROSS[0])],
            vec![mk(1, MB_CROSS[0]), mk(1, MB_CROSS[0]), mk(0, MB_CROSS[1]), mk(0, MB_CROSS[1])],
            vec![mk(1, MB_CROSS[1]), mk(1, MB_CROSS[1]), mk(0, MB_CROSS[2]), mk(0, MB_CROSS[2])],
            vec![mk(1, MB_CROSS[2]), mk(1, MB_CROSS[2])],
        ];
    }
}

impl MasteringReality {
    /// Push nonzero counters to the diagnostics ring and reset
    /// the window. Ring pushes only: safe on the audio thread.
    fn flush_diag_summary(&mut self) {
        if self.diag_ceiling_frames > 0 {
            diag::audio_event(diag::AUDIO_SUMMARY_CEILING,
                self.diag_ceiling_frames, self.diag_frames);
        }
        if self.diag_clip_frames > 0 {
            diag::audio_event(diag::AUDIO_SUMMARY_CLIP,
                self.diag_clip_frames, self.diag_frames);
        }
        if self.diag_over_frames > 0 || self.diag_nonfinite_frames > 0 {
            diag::audio_event(diag::AUDIO_SUMMARY_INPUT,
                self.diag_over_frames, self.diag_nonfinite_frames);
        }
        self.diag_frames = 0;
        self.diag_ceiling_frames = 0;
        self.diag_clip_frames = 0;
        self.diag_over_frames = 0;
        self.diag_nonfinite_frames = 0;
    }
}

impl Plugin for MasteringReality {
    const NAME: &'static str = "Mastering Reality";
    const VENDOR: &'static str = "Shawn Rodis";
    const URL: &'static str = "https://github.com/shawnrodis/MasteringReality";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = VERSION;
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[],
        aux_output_ports: &[],
        names: PortNames::const_default(),
    }];
    const MIDI_INPUT: MidiConfig = MidiConfig::None;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::None;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();
    fn params(&self) -> Arc<dyn Params> { self.params.clone() }
    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(self.params.clone(), self.shared.clone())
    }
    fn initialize(&mut self, _layout: &AudioIOLayout, buffer_config: &BufferConfig,
                  context: &mut impl InitContext<Self>) -> bool {
        diag::init(VERSION);
        self.sr = buffer_config.sample_rate;
        diag::log_line(format!(
            "host initialize: sample rate {} Hz, max block {} samples, mode {:?}, {}",
            buffer_config.sample_rate, buffer_config.max_buffer_size,
            buffer_config.process_mode,
            if updater::is_standalone() { "standalone" } else { "plugin" }));
        self.offline = matches!(buffer_config.process_mode, ProcessMode::Offline);
        if let Ok(mut s) = self.shared.lock() { s.offline = self.offline; }
        self.limiter.prepare(self.sr);
        self.loudness.prepare(self.sr);
        self.spectrum.reset();
        self.update_coeffs();
        context.set_latency_samples(self.limiter.latency() as u32);
        diag::log_line(format!(
            "host initialize: latency {} samples, offline={}",
            self.limiter.latency(), self.offline));
        true
    }
    fn reset(&mut self) {
        // Ring push only: reset may run on the audio thread.
        // Flush the summary window first so a render/bounce
        // ending in reset still reports its counts.
        self.flush_diag_summary();
        diag::audio_event(diag::AUDIO_RESET, 0, 0);
        self.hpf.reset();
        self.lowpass.iter_mut().for_each(|s| s.reset());
        self.eq.iter_mut().for_each(|s| s.reset());
        self.mb_comp.iter_mut().for_each(|c| c.reset());
        self.bus_comp.reset();
        self.limiter.prepare(self.sr);
        self.loudness.reset();
    }
    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers,
               context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        // Diagnostics: one compare per block; on change, a
        // fixed-size ring push (no IO, locking, or allocation).
        if buffer.samples() != self.last_block {
            self.last_block = buffer.samples();
            diag::audio_event(diag::AUDIO_BLOCK_SIZE,
                self.last_block as u64, self.sr.to_bits() as u64);
        }
        let p = self.params.clone();
        let offline = self.offline;
        let _ = context;
        // Refresh coefficients ~ every 512 samples (param changes, auto EQ).
        self.coeff_counter += buffer.samples();
        if self.coeff_counter >= 512 {
            self.coeff_counter = 0;
            // Coefficient refresh; multiband crossover state
            // is preserved inside update_coeffs (it rebuilds
            // only on a sample-rate change).
            self.update_coeffs();
        }
        // try_lock: never block audio on the UI thread; a
        // contended block simply retries the reset check on
        // the next block.
        let reset = match self.shared.try_lock() {
            Ok(mut s) if s.reset_analysis => {
                s.reset_analysis = false;
                true
            }
            _ => false,
        };
        if reset {
            self.spectrum.reset();
            self.input_peak_lin = 0.0;
            self.live_peak_lin = 0.0; self.live_rms_sq = 0.0;
            self.input_rms_acc = 0.0; self.input_rms_n = 0;
            self.loudness.reset();
            self.mb_stats.iter_mut().for_each(|b| b.reset());
        }
        let room_active = p.room_on.value() && !offline;
        if room_active {
            let key = (self.sr.to_bits(), p.room_freq.value().to_bits(),
                       p.room_q.value().to_bits(), p.room_gain.value().to_bits());
            if self.room_coeff_key != Some(key) {
                self.room_coeff_key = Some(key);
                self.room_notch.0[0].notch(
                    self.sr, p.room_freq.value(), p.room_q.value(), p.room_gain.value());
                let coeffs = self.room_notch.0[0];
                self.room_notch.0[1].copy_coeffs_from(&coeffs);
            }
        }
        // A/B reference playback state: try_lock only (see
        // ab_playback) — a contended block replays the cached
        // reference or falls back to the processed chain, it
        // never blocks the audio thread on the UI.
        let ref_play = ab_playback(
            &self.shared, p.ab_ref.value(), &mut self.ref_cache);

        let out_gain = 10f32.powf(p.output_gain.value() / 20.0);
        let mb = p.mb_params();
        let mb_makeup = p.mb_makeup();
        // Per-block constants (no parameter smoothing in this
        // plugin, so these are exact): every powf/exp below was
        // recomputed per sample — trim, low-pass gain, 4x
        // multiband makeup + compressor coeffs, bus makeup +
        // coeffs, clip drive, limiter ceiling/release, codec
        // coefficient, meter decay/alpha.
        self.spectrum.analyzer_mode = p.analyzer_mode.value().round() as i32;
        let trim = 10f32.powf(p.input_trim.value() / 20.0);
        let lowpass_gain = 10f32.powf(p.lowpass_gain.value() / 20.0);
        let mb_makeup_lin: [f32; 4] =
            std::array::from_fn(|i| 10f32.powf(mb_makeup[i] / 20.0));
        let mb_coeffs: [dsp::CompCoeffs; 4] = std::array::from_fn(|i| {
            Compressor::coeffs(self.sr, mb[i].0, mb[i].1,
                               MB_ATTACK[i], MB_RELEASE[i])
        });
        let bus_coeffs = Compressor::coeffs(
            self.sr, p.bus_thr.value(), p.bus_ratio.value(),
            p.bus_attack.value(), p.bus_release.value());
        let bus_makeup_lin = 10f32.powf(p.bus_makeup.value() / 20.0);
        let clip = {
            let drive_db = p.clip_drive.value();
            if drive_db > 0.01 {
                let drive = 10f32.powf(drive_db / 20.0);
                Some((drive, drive.tanh().max(0.5)))
            } else { None }
        };
        let ceiling = 10f32.powf(p.ceiling.value() / 20.0);
        let limiter_rel = (-1.0 / (0.08 * self.sr)).exp();
        let codec_a = 1.0 - (-2.0 * std::f32::consts::PI
            * 16000.0 / self.sr).exp();
        // Live peak decay ~12 dB/s, as a per-sample linear factor.
        let live_decay = 10f32.powf(-12.0 / (20.0 * self.sr));
        let rms_alpha = 1.0 / (self.sr as f64 * 0.25);
        // Toggle states once per block (no sample-accurate
        // automation in this plugin, so these are exact; was a
        // param read per toggle per sample).
        let (hpf_on, lowpass_on, mb_on, bus_on, mono_check, codec_on) = (
            p.hpf_on.value(), p.lowpass_on.value(), p.mb_on.value(),
            p.bus_on.value(), p.mono_check.value(),
            p.codec_on.value() && !offline);
        for mut frame in buffer.iter_samples() {
            let mut x = [*frame.get_mut(0).unwrap(), *frame.get_mut(1).unwrap()];
            // Input assessment: raw peak/RMS before trim/chain.
            {
                self.diag_frames += 1;
                if !x[0].is_finite() || !x[1].is_finite() {
                    self.diag_nonfinite_frames += 1;
                } else if x[0].abs() > 1.0 || x[1].abs() > 1.0 {
                    self.diag_over_frames += 1;
                }
                let pk = x[0].abs().max(x[1].abs());
                if pk > self.input_peak_lin { self.input_peak_lin = pk; }
                // Live indicator: peak decays ~12 dB/s, RMS ~250 ms EMA.
                if pk > self.live_peak_lin { self.live_peak_lin = pk; }
                else { self.live_peak_lin *= live_decay; }
                let (xl, xr) = (x[0] as f64, x[1] as f64);
                let ms = (xl * xl + xr * xr) * 0.5;
                self.live_rms_sq += rms_alpha * (ms - self.live_rms_sq);
                self.input_rms_acc += ms;
                self.input_rms_n += 1;
            }
            x = [x[0] * trim, x[1] * trim];
            // Analyze the input as it plays through.
            self.spectrum.push_stereo(x[0], x[1], self.sr);
            if hpf_on {
                for ch in 0..2 { x[ch] = self.hpf.0[ch].process(x[ch]); }
            }
            if lowpass_on {
                for stage in &mut self.lowpass {
                    for ch in 0..2 { x[ch] = stage.0[ch].process(x[ch]); }
                }
                x = [x[0] * lowpass_gain, x[1] * lowpass_gain];
            }
            for band in &mut self.eq {
                for ch in 0..2 { x[ch] = band.0[ch].process(x[ch]); }
            }
            if mb_on {
                let mut sum = [0f32; 2];
                for band in 0..4 {
                    let mut b = x;
                    for f in &mut self.mb_filters[band] {
                        for ch in 0..2 { b[ch] = f.0[ch].process(b[ch]); }
                    }
                    self.mb_stats[band].push(0.5 * (b[0] + b[1]));
                    let det = b[0].abs().max(b[1].abs());
                    let g = self.mb_comp[band].gain_with(det, &mb_coeffs[band]);
                    let g = g * mb_makeup_lin[band];
                    sum[0] += b[0] * g;
                    sum[1] += b[1] * g;
                }
                x = sum;
            }
            if bus_on {
                let det = x[0].abs().max(x[1].abs());
                let g = self.bus_comp.gain_with(det, &bus_coeffs);
                let g = g * bus_makeup_lin;
                x[0] *= g; x[1] *= g;
            }
            if let Some((drive, denom)) = clip {
                let pre = x[0].abs().max(x[1].abs());
                x = [soft_clip_prepared(x[0], drive, denom),
                     soft_clip_prepared(x[1], drive, denom)];
                let post = x[0].abs().max(x[1].abs());
                // >0.1 dB peak reduction = clipper audibly working.
                if pre > 0.0 && post < pre * 0.9886 {
                    self.diag_clip_frames += 1;
                }
            }
            x = [x[0] * out_gain, x[1] * out_gain];
            if x[0].abs() > ceiling || x[1].abs() > ceiling {
                self.diag_ceiling_frames += 1;
            }
            x = self.limiter.process_prepared(x, ceiling, limiter_rel);
            self.loudness.process(x);
            self.corr_acc[0] += (x[0] as f64) * (x[1] as f64);
            self.corr_acc[1] += (x[0] as f64) * (x[0] as f64);
            self.corr_acc[2] += (x[1] as f64) * (x[1] as f64);
            if mono_check {
                let m = 0.5 * (x[0] + x[1]);
                x = [m, m];
            }
            if room_active {
                for ch in 0..2 { x[ch] = self.room_notch.0[ch].process(x[ch]); }
            }
            // Codec preview (monitor only, never prints): rough
            // streaming-encode approximation — 16 kHz lowpass +
            // coarse quantization. Clearly a preview, not a codec.
            if codec_on {
                for ch in 0..2 {
                    self.codec_lp[ch] += codec_a * (x[ch] - self.codec_lp[ch]);
                    let q = 2048.0;
                    x[ch] = (self.codec_lp[ch] * q).round() / q;
                }
            }
            if let Some((samples, ref_gain)) = &ref_play {
                if !samples.is_empty() {
                    let r = samples[self.ref_pos % samples.len()];
                    self.ref_pos += 1;
                    x = [r[0] * ref_gain, r[1] * ref_gain];
                }
            }
            *frame.get_mut(0).unwrap() = x[0];
            *frame.get_mut(1).unwrap() = x[1];
        }
        // 30 s of audio per summary window.
        if self.diag_frames >= (self.sr.max(1.0) * 30.0) as u64 {
            self.flush_diag_summary();
        }
        // Publish meters.
        if let Ok(mut s) = self.shared.try_lock() {
            s.momentary = self.loudness.momentary;
            s.short_term = self.loudness.short_term;
            s.integrated = self.loudness.integrated;
            s.recent_lufs = self.loudness.recent_lufs;
            s.true_peak = self.loudness.true_peak_db;
            s.limiter_gr = self.limiter.gr_db();
            s.bus_gr = self.bus_comp.gr_db;
            for i in 0..4 { s.mb_gr[i] = self.mb_comp[i].gr_db; }
            for i in 0..4 {
                let st = &self.mb_stats[i];
                s.input_band_dynamics[i] = (st.rms_db, st.peak_db);
            }
            s.live_spectrum = self.spectrum.live_bins;
            s.live_modes = self.spectrum.live_modes;
            s.input_peak_db =
                (20.0 * (self.input_peak_lin + 1e-9).log10()).max(-70.0);
            s.live_input_peak_db =
                (20.0 * (self.live_peak_lin + 1e-9).log10()).max(-70.0);
            s.live_input_rms_db =
                (10.0 * (self.live_rms_sq + 1e-12).log10()) as f32;
            let denom = (self.corr_acc[1] * self.corr_acc[2]).sqrt();
            s.correlation = if denom > 1e-12 {
                (self.corr_acc[0] / denom).clamp(-1.0, 1.0) as f32
            } else { 1.0 };
            self.corr_acc = [self.corr_acc[0] * 0.9,
                             self.corr_acc[1] * 0.9, self.corr_acc[2] * 0.9];
            s.input_rms_db = if self.input_rms_n > 0 {
                (10.0 * (self.input_rms_acc / self.input_rms_n as f64 + 1e-12).log10()) as f32
            } else { -70.0 };
            if self.spectrum.frames > 4 {
                s.input_curve = self.spectrum.normalized();
                s.input_analyzed = true;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for MasteringReality {
    const CLAP_ID: &'static str = "com.shawnrodis.mastering-reality";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("All-in-one mastering: reference match, multiband, soft clip, true-peak limit, LUFS auto-target, room correction");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect, ClapFeature::Mastering, ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for MasteringReality {
    const VST3_CLASS_ID: [u8; 16] = *b"MasteringReality";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Fx, Vst3SubCategory::Mastering,
    ];
}

nih_export_clap!(MasteringReality);
nih_export_vst3!(MasteringReality);

#[cfg(test)]
mod dyn_tests {
    use super::{ab_playback, dynamic_eq_offset, ReferenceInfo, Shared};
    use std::sync::{Arc, Mutex};

    fn shared_with_reference() -> Mutex<Shared> {
        Mutex::new(Shared {
            integrated: -14.0,
            reference: Some(Arc::new(ReferenceInfo {
                name: "ref".into(),
                curve: [0.0; super::EQ_BANDS],
                integrated_lufs: -20.0,
                band_dynamics: [(0.0, 0.0); 4],
                true_peak_db: -1.0,
                samples: Arc::new(vec![[0.5, -0.5]]),
                sample_rate: 48000.0,
            })),
            ..Default::default()
        })
    }

    #[test]
    fn ab_playback_never_blocks_on_contention() {
        let shared = shared_with_reference();
        let mut cache = None;
        // Uncontended: reference + loudness-match gain (+6 dB).
        let (samples, gain) = ab_playback(&shared, true, &mut cache).unwrap();
        assert_eq!(samples[0], [0.5, -0.5]);
        assert!((gain - 10f32.powf(6.0 / 20.0)).abs() < 1e-6);
        // Contended (UI holds the lock): the cached state plays
        // instead of blocking — this call returning at all is
        // the proof; the old blocking lock would hang here.
        let _ui = shared.lock().unwrap();
        let (samples, gain2) = ab_playback(&shared, true, &mut cache).unwrap();
        assert_eq!(samples[0], [0.5, -0.5]);
        assert_eq!(gain2, gain);
        // A/B off clears the cache even while contended, so a
        // later contended re-enable falls back to the processed
        // chain (None) rather than replaying a stale reference.
        assert!(ab_playback(&shared, false, &mut cache).is_none());
        assert!(ab_playback(&shared, true, &mut cache).is_none());
    }

    #[test]
    fn ab_playback_no_reference_is_processed_chain() {
        let shared = Mutex::new(Shared::default());
        let mut cache = None;
        assert!(ab_playback(&shared, true, &mut cache).is_none());
        let _ui = shared.lock().unwrap();
        assert!(ab_playback(&shared, true, &mut cache).is_none());
    }
    #[test]
    fn dynamic_eq_behaviour() {
        assert_eq!(dynamic_eq_offset(-30.0, -24.0, -6.0), 0.0); // below thr
        assert_eq!(dynamic_eq_offset(-12.0, -24.0, -6.0), -6.0); // +12 over = full
        assert!((dynamic_eq_offset(-18.0, -24.0, -6.0) + 3.0).abs() < 0.01);
        assert_eq!(dynamic_eq_offset(-6.0, -24.0, 0.0), 0.0); // range 0 off
        assert_eq!(dynamic_eq_offset(f32::NAN, -24.0, -6.0), 0.0);
        assert_eq!(dynamic_eq_offset(0.0, -24.0, 99.0), 12.0); // clamped
    }
}
