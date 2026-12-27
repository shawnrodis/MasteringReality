//! Spectral analysis for reference curve matching + auto suggestions,
//! and reference file decoding (MP3/WAV/FLAC via symphonia).

use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::sync::Arc;

pub const EQ_BANDS: usize = 8;
pub const EQ_FREQS: [f32; EQ_BANDS] = [60.0, 150.0, 400.0, 1000.0, 2500.0, 5000.0, 8000.0, 12000.0];
pub const EQ_QS: [f32; EQ_BANDS] = [0.7, 0.9, 1.0, 1.0, 1.0, 1.1, 1.1, 0.7];

const FFT_SIZE: usize = 8192;

/// Long-term average spectrum in EQ bands (dB, relative).
pub struct Spectrum {
    buffer: Vec<f32>,
    pos: usize,
    filled: usize,
    since_fft: usize,
    pub band_db: [f64; EQ_BANDS],
    /// Accumulated band power (energy-domain averaging: loud
    /// sections dominate the curve like they dominate perception;
    /// the old dB-domain running average weighted a quiet intro
    /// the same as the chorus and barely moved after minutes).
    band_energy: [f64; EQ_BANDS],
    /// Live analyzer trace: 64 log-spaced bins 40 Hz-16 kHz, dB,
    /// smoothed (fast attack, slow release). Display only.
    pub live_bins: [f32; 64],
    /// Analyzer modes: [L+R sum, L, R, Mid, Side] 64 log bins.
    pub live_modes: [[f32; 64]; 5],
    buffer_r: Vec<f32>,
    pub frames: u64,
    /// Selected analyzer mode (0 Off, 1 L+R sum, 2 L/R, 3 S/M).
    /// Only the selected traces get an FFT: the sum/mid trace
    /// rides the band-analysis FFT, so Off/sum cost 1 FFT per
    /// analyze, S/M 2, L/R 3 (was always 6).
    pub analyzer_mode: i32,
    fft: Arc<dyn Fft<f32>>,
    /// Reused FFT scratch (analyze used to allocate a fresh
    /// 8192-complex buffer per FFT, plus 5 channel Vecs).
    scratch: Vec<Complex<f32>>,
    /// Bin -> live-trace index table (-1 = outside 40 Hz-16 kHz),
    /// rebuilt only when the sample rate changes; replaces a
    /// per-bin ln() on every analyze.
    bin_idx: Vec<i16>,
    bin_idx_sr: f32,
    window: Vec<f32>,
}

impl Spectrum {
    pub fn new() -> Self {
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        Self {
            buffer: vec![0.0; FFT_SIZE], buffer_r: vec![0.0; FFT_SIZE],
            pos: 0, filled: 0, since_fft: 0,
            band_db: [0.0; EQ_BANDS], band_energy: [0.0; EQ_BANDS],
            live_bins: [-70.0; 64], live_modes: [[-70.0; 64]; 5], frames: 0,
            analyzer_mode: 1,
            fft: FftPlanner::new().plan_fft_forward(FFT_SIZE),
            scratch: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            bin_idx: Vec::new(), bin_idx_sr: 0.0,
            window,
        }
    }
    pub fn reset(&mut self) {
        self.band_db = [0.0; EQ_BANDS];
        self.band_energy = [0.0; EQ_BANDS];
        self.live_bins = [-70.0; 64];
        self.live_modes = [[-70.0; 64]; 5];
        self.frames = 0; self.filled = 0; self.pos = 0; self.since_fft = 0;
    }
    pub fn push(&mut self, mono: f32, sr: f32) {
        self.push_stereo(mono, mono, sr);
    }
    pub fn push_stereo(&mut self, l: f32, r: f32, sr: f32) {
        self.buffer[self.pos] = 0.5 * (l + r);
        self.buffer_r[self.pos] = r;
        // stash L in a side channel via buffer delta: L = 2*sum - R
        let mono = 0.5 * (l + r);
        let _ = mono;
        self.pos = (self.pos + 1) % FFT_SIZE;
        self.filled = (self.filled + 1).min(FFT_SIZE);
        self.since_fft += 1;
        if self.filled >= FFT_SIZE && self.since_fft >= 4096 {
            self.since_fft = 0;
            self.analyze(sr);
        }
    }
    fn analyze(&mut self, sr: f32) {
        if self.bin_idx_sr != sr {
            let bin_hz = sr / FFT_SIZE as f32;
            self.bin_idx = (0..FFT_SIZE / 2).map(|bin| {
                let f = bin as f32 * bin_hz;
                if !(40.0..=16000.0).contains(&f) { return -1; }
                let t = (f.ln() - 40f32.ln()) / (16000f32.ln() - 40f32.ln());
                ((t * 64.0) as usize).min(63) as i16
            }).collect();
            self.bin_idx_sr = sr;
        }
        // Sum channel FFT: band curve + sum/mid traces.
        self.fill_scratch(0);
        self.fft.process(&mut self.scratch);
        // Band edges: geometric midpoints between centers.
        let mut edges = [0f32; EQ_BANDS + 1];
        edges[0] = 25.0;
        for i in 1..EQ_BANDS {
            edges[i] = (EQ_FREQS[i - 1] * EQ_FREQS[i]).sqrt();
        }
        edges[EQ_BANDS] = 18000.0;
        let bin_hz = sr / FFT_SIZE as f32;
        let mut sums = [0f64; EQ_BANDS];
        let mut counts = [0usize; EQ_BANDS];
        for (bin, c) in self.scratch.iter().enumerate().take(FFT_SIZE / 2) {
            let f = bin as f32 * bin_hz;
            if f < edges[0] || f > edges[EQ_BANDS] { continue; }
            let mag2 = (c.norm_sqr()) as f64;
            for b in 0..EQ_BANDS {
                if f >= edges[b] && f < edges[b + 1] {
                    sums[b] += mag2; counts[b] += 1; break;
                }
            }
        }
        // Live traces (before the silence skip so the trace falls
        // to the floor in quiet parts). Sum (mode 0) and Mid
        // (mode 3) are the same signal as the band FFT, so both
        // stay warm for free; only the selected extra traces
        // (L/R, or Side) pay for their own FFT. Unselected L/R/
        // Side traces hold their last value until reselected.
        let peak = self.trace_peak();
        self.smooth_trace(0, &peak);
        self.smooth_trace(3, &peak);
        self.live_bins = self.live_modes[0];
        match self.analyzer_mode {
            2 => {
                for m in [1usize, 2] {
                    self.fill_scratch(m);
                    self.fft.process(&mut self.scratch);
                    let peak = self.trace_peak();
                    self.smooth_trace(m, &peak);
                }
            }
            3 => {
                self.fill_scratch(4);
                self.fft.process(&mut self.scratch);
                let peak = self.trace_peak();
                self.smooth_trace(4, &peak);
            }
            _ => {}
        }
        // Skip near-silent frames so intros/silence don't skew the curve.
        let total: f64 = sums.iter().sum();
        if total < 1e-4 { return; }
        for b in 0..EQ_BANDS {
            if counts[b] > 0 {
                self.band_energy[b] += sums[b] / counts[b] as f64;
                let avg = self.band_energy[b] / (self.frames as f64 + 1.0);
                self.band_db[b] = 10.0 * (avg + 1e-12).log10();
            }
        }
        self.frames += 1;
    }
    /// Window one analyzer channel into the FFT scratch.
    /// Channels: 0 sum (= 3 mid), 1 L, 2 R, 4 Side.
    fn fill_scratch(&mut self, mode: usize) {
        for i in 0..FFT_SIZE {
            let sum = self.buffer[(self.pos + i) % FFT_SIZE];
            let v = match mode {
                0 | 3 => sum,
                2 => self.buffer_r[(self.pos + i) % FFT_SIZE],
                _ => {
                    let r = self.buffer_r[(self.pos + i) % FFT_SIZE];
                    let l = 2.0 * sum - r;
                    if mode == 1 { l } else { 0.5 * (l - r) }
                }
            };
            self.scratch[i] = Complex::new(v * self.window[i], 0.0);
        }
    }
    /// 64-bin peak trace (dB) from the FFT scratch. Peaks are
    /// picked by magnitude and converted to dB once per bin
    /// (was a log10 per FFT bin); same peak values.
    fn trace_peak(&self) -> [f32; 64] {
        let mut best = [Complex::new(0.0f32, 0.0); 64];
        let mut best_sqr = [0f32; 64];
        for (bin, c) in self.scratch.iter().enumerate().take(FFT_SIZE / 2) {
            let idx = self.bin_idx[bin];
            if idx < 0 { continue; }
            let sqr = c.norm_sqr();
            if sqr > best_sqr[idx as usize] {
                best_sqr[idx as usize] = sqr;
                best[idx as usize] = *c;
            }
        }
        let mut peak = [-70.0f32; 64];
        for i in 0..64 {
            let db = 20.0 * (best[i].norm() / FFT_SIZE as f32 * 4.0 + 1e-9).log10();
            if db > peak[i] { peak[i] = db; }
        }
        peak
    }
    fn smooth_trace(&mut self, mode: usize, peak: &[f32; 64]) {
        for i in 0..64 {
            let target = peak[i].clamp(-70.0, 6.0);
            // Fast attack, slow release.
            self.live_modes[mode][i] = if target > self.live_modes[mode][i] {
                self.live_modes[mode][i] + (target - self.live_modes[mode][i]) * 0.7
            } else {
                self.live_modes[mode][i] + (target - self.live_modes[mode][i]) * 0.18
            };
        }
    }
    /// Curve normalized to zero mean across bands (shape only).
    /// The old 1 kHz-only normalization meant any midrange level
    /// difference offset the ENTIRE curve and skewed every
    /// correction (Shawn: EQ match "doesn't sound like the EQ
    /// curve of the song at all").
    pub fn normalized(&self) -> [f32; EQ_BANDS] {
        let mean = self.band_db.iter().sum::<f64>() / EQ_BANDS as f64;
        let mut out = [0f32; EQ_BANDS];
        for i in 0..EQ_BANDS { out[i] = (self.band_db[i] - mean) as f32; }
        out
    }
}

pub struct ReferenceInfo {
    pub name: String,
    pub curve: [f32; EQ_BANDS],
    pub integrated_lufs: f32,
    /// Per-multiband dynamics (rms_db, peak_db) at crossovers 120/800/4000.
    pub band_dynamics: [(f32, f32); 4],
    pub true_peak_db: f32,
    pub samples: Arc<Vec<[f32; 2]>>,
    pub sample_rate: f32,
}

/// Decode an audio file to stereo f32 and analyze it.
pub fn load_reference(path: &std::path::Path) -> Result<ReferenceInfo, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("no audio track")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let sr = track.codec_params.sample_rate.unwrap_or(44100) as f32;
    let channels = track.codec_params.channels.map(|c| c.count()).unwrap_or(2);
    let mut samples: Vec<[f32; 2]> = Vec::new();
    let (mut skipped_packets, mut decode_errors, mut capped) = (0u64, 0u64, false);
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id { skipped_packets += 1; continue; }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                let ch = spec.channels.count().max(1);
                for frame in buf.samples().chunks(ch) {
                    let l = frame[0];
                    let r = if ch > 1 { frame[1] } else { l };
                    samples.push([l, r]);
                }
            }
            Err(_) => { decode_errors += 1; continue; }
        }
        if samples.len() > (sr as usize) * 60 * 15 {
            capped = true; break; // cap 15 min
        }
    }
    if skipped_packets > 0 || decode_errors > 0 || capped {
        crate::diag::log_line(format!(
            "reference decode: {channels} channel(s), {skipped_packets} skipped packet(s), {decode_errors} decode error(s){}",
            if capped { ", truncated at 15 min cap" } else { "" }));
    }
    if samples.is_empty() { return Err("no audio decoded".into()); }
    let mut spec = Spectrum::new();
    let mut loud = crate::loudness::Loudness::new();
    loud.prepare(sr);
    for frame in &samples {
        spec.push(0.5 * (frame[0] + frame[1]), sr);
        loud.process(*frame);
    }
    // Per-band dynamics through the same crossovers as the multiband.
    let band_dynamics = {
        use crate::dsp::Biquad;
        let cross = [120.0f32, 800.0, 4000.0];
        let mut lp = [Biquad::new(), Biquad::new(), Biquad::new()];
        let mut hp = [Biquad::new(), Biquad::new(), Biquad::new()];
        for i in 0..3 {
            lp[i].lowpass(sr, cross[i], 0.707);
            hp[i].highpass(sr, cross[i], 0.707);
        }
        let mut stats = [BandStats::default(); 4];
        for frame in &samples {
            let mono = 0.5 * (frame[0] + frame[1]);
            let low = lp[0].process(mono);
            let rest1 = hp[0].process(mono);
            let lowmid = lp[1].process(rest1);
            let rest2 = hp[1].process(rest1);
            let highmid = lp[2].process(rest2);
            let high = hp[2].process(rest2);
            for (i, v) in [low, lowmid, highmid, high].iter().enumerate() {
                stats[i].push(*v);
            }
        }
        std::array::from_fn(|i| {
            let st = &stats[i];
            let rms = if st.count > 0 {
                (10.0 * (st.sum_sq / st.count as f64 + 1e-12).log10()) as f32
            } else { -70.0 };
            (rms, st.peak_db)
        })
    };
    Ok(ReferenceInfo {
        band_dynamics,
        true_peak_db: loud.true_peak_db,
        name: path.file_name().map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "reference".into()),
        curve: spec.normalized(),
        integrated_lufs: loud.integrated,
        samples: Arc::new(samples),
        sample_rate: sr,
    })
}

/// Suggested corrective EQ gains (dB per band) to move the
/// track's tonal SHAPE toward the reference's.
///
/// Fixes vs the old (reference-input).clamp(-4,4):
/// - Mean offset removed: match shape, not absolute level (an
///   overall level difference must not become a broadband boost/
///   cut fighting the loudness stage).
/// - Neighbor smoothing so corrections are musical curves, not
///   zigzag boosts/cuts between adjacent bands.
/// - Cap ±6 dB in the mids (the old ±4 left curves visibly apart
///   when bands differed by 6-8 dB), ±4 dB at the 60 Hz / 12 kHz
///   extremes to protect sub rumble and harshness, soft-kneed.
pub fn suggest_eq(input: &[f32; EQ_BANDS], reference: &[f32; EQ_BANDS]) -> [f32; EQ_BANDS] {
    // Panic/NaN guard: non-finite analysis values (silence,
    // corrupt reference) become 0 — Auto match must never crash
    // or poison the DSP with NaN gains.
    let clean = |v: f32| if v.is_finite() { v.clamp(-60.0, 30.0) } else { 0.0 };
    let mut diff = [0f32; EQ_BANDS];
    for i in 0..EQ_BANDS { diff[i] = clean(reference[i]) - clean(input[i]); }
    let mean = diff.iter().sum::<f32>() / EQ_BANDS as f32;
    for d in &mut diff { *d -= mean; }
    // Smooth across neighbors (0.25 / 0.5 / 0.25).
    let mut smooth = [0f32; EQ_BANDS];
    for i in 0..EQ_BANDS {
        let lo = if i == 0 { diff[0] } else { diff[i - 1] };
        let hi = if i == EQ_BANDS - 1 { diff[EQ_BANDS - 1] } else { diff[i + 1] };
        smooth[i] = 0.25 * lo + 0.5 * diff[i] + 0.25 * hi;
    }
    let mut out = [0f32; EQ_BANDS];
    for i in 0..EQ_BANDS {
        let cap = if i == 0 || i == EQ_BANDS - 1 { 4.0 } else { 6.0 };
        // Soft knee: full correction inside cap, eases beyond.
        out[i] = cap * (smooth[i] / cap).tanh();
    }
    out
}

#[cfg(test)]
mod eq_tests {
    use super::{suggest_eq, EQ_BANDS};

    fn shape(c: &[f32; EQ_BANDS]) -> [f32; EQ_BANDS] {
        let m = c.iter().sum::<f32>() / EQ_BANDS as f32;
        std::array::from_fn(|i| c[i] - m)
    }

    #[test]
    fn after_eq_approx_equals_reference_shape() {
        // Synthetic track vs reference with realistic differences.
        let input = [6.0, 5.0, 2.0, 0.0, -1.0, -3.0, -5.0, -8.0];
        let reference = [3.0, 4.0, 3.0, 1.0, 1.0, 0.0, -1.0, -3.0];
        let corr = suggest_eq(&input, &reference);
        let after: [f32; EQ_BANDS] =
            std::array::from_fn(|i| input[i] + corr[i]);
        let (a, r) = (shape(&after), shape(&reference));
        for i in 0..EQ_BANDS {
            assert!((a[i] - r[i]).abs() < 1.6,
                "band {i}: after {} vs reference {}", a[i], r[i]);
        }
        // And strictly closer than no correction.
        let err = |c: &[f32; EQ_BANDS]| -> f32 {
            shape(c).iter().zip(shape(&reference))
                .map(|(x, y)| (x - y).abs()).sum()
        };
        assert!(err(&after) < err(&input) * 0.45);
    }

    #[test]
    fn sign_is_correct_boost_where_reference_is_hotter() {
        let input = [0.0; EQ_BANDS];
        let mut reference = [0.0; EQ_BANDS];
        reference[5] = 4.0; // reference hotter at 5 kHz
        let corr = suggest_eq(&input, &reference);
        assert!(corr[5] > 1.0, "should boost 5k, got {}", corr[5]);
        // Reference colder in lows -> cut lows.
        let mut reference2 = [0.0; EQ_BANDS];
        reference2[0] = -4.0;
        assert!(suggest_eq(&input, &reference2)[0] < -1.0);
    }

    #[test]
    fn overall_level_offset_does_not_skew_correction() {
        let input = [6.0, 5.0, 2.0, 0.0, -1.0, -3.0, -5.0, -8.0];
        let reference = [3.0, 4.0, 3.0, 1.0, 1.0, 0.0, -1.0, -3.0];
        let louder_ref: [f32; EQ_BANDS] =
            std::array::from_fn(|i| reference[i] + 10.0);
        let a = suggest_eq(&input, &reference);
        let b = suggest_eq(&input, &louder_ref);
        for i in 0..EQ_BANDS {
            assert!((a[i] - b[i]).abs() < 1e-4,
                "band {i} changed with pure level offset");
        }
    }

    #[test]
    fn non_finite_inputs_never_panic_or_poison() {
        // Auto match press with silence/corrupt analysis must
        // produce finite, capped corrections (host-crash guard).
        let input = [f32::NAN, f32::INFINITY, -70.0, 0.0,
                     f32::NEG_INFINITY, 1e30, -1e30, f32::NAN];
        let reference = [0.0; EQ_BANDS];
        let corr = suggest_eq(&input, &reference);
        assert!(corr.iter().all(|c| c.is_finite() && c.abs() <= 6.0),
            "corrections must be finite/capped: {corr:?}");
        let corr2 = suggest_eq(&reference, &input);
        assert!(corr2.iter().all(|c| c.is_finite() && c.abs() <= 6.0));
    }

    #[test]
    fn extremes_are_protected() {
        let input = [0.0; EQ_BANDS];
        let reference = [20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 20.0];
        let corr = suggest_eq(&input, &reference);
        assert!(corr[0] <= 4.0 && corr[EQ_BANDS - 1] <= 4.0);
        assert!(corr.iter().all(|c| c.abs() <= 6.0));
    }
}

/// Band dynamics stats for multiband auto-suggest.
#[derive(Clone, Copy, Default)]
pub struct BandStats {
    pub peak_db: f32,
    pub rms_db: f32,
    peak_lin: f32,
    sum_sq: f64,
    count: u64,
}
impl BandStats {
    pub fn push(&mut self, x: f32) {
        let a = x.abs();
        // Linear-domain peak: dB conversion only on a new max
        // (was a log10 per sample); same peak_db value.
        if a > self.peak_lin || self.count == 0 {
            self.peak_lin = a;
            self.peak_db = 20.0 * (a + 1e-9).log10();
        }
        self.sum_sq += (x as f64) * (x as f64);
        self.count += 1;
        if self.count % 4096 == 0 {
            self.rms_db = (10.0 * (self.sum_sq / self.count as f64 + 1e-12).log10()) as f32;
        }
    }
    pub fn reset(&mut self) { *self = Self::default(); }
}

/// Suggest (threshold, ratio, attack_ms, release_ms) per band from stats.
/// Aims for gentle glue: threshold a bit above RMS, ratio by crest factor.
pub fn suggest_comp(stats: &BandStats, band: usize) -> (f32, f32, f32, f32) {
    // Gentle (Shawn: auto "cuts down on perceived volume a lot"):
    // threshold midway between RMS and peak, low ratios — target
    // ~1-3 dB GR on peaks, control/glue not volume loss. Makeup
    // gain (editor) compensates the average GR.
    let crest = (stats.peak_db - stats.rms_db).clamp(3.0, 24.0);
    let threshold = (stats.rms_db + crest * 0.55).clamp(-40.0, -3.0);
    let ratio = (1.3 + crest / 20.0).clamp(1.3, 2.5);
    let (attack, release) = match band {
        0 => (30.0, 250.0),   // low: slow, don't distort
        1 => (15.0, 180.0),
        2 => (8.0, 140.0),
        _ => (3.0, 100.0),    // high: faster
    };
    (threshold, ratio, attack, release)
}

/// Reference-aware suggestion: start from the user's own dynamics, then
/// nudge threshold/ratio so the band's crest factor moves toward the
/// reference's. Gentle and capped; still fine-tunable after.
pub fn suggest_comp_ref(user: &BandStats, reference: (f32, f32), band: usize)
    -> (f32, f32, f32, f32)
{
    let (thr, ratio, attack, release) = suggest_comp(user, band);
    let user_crest = user.peak_db - user.rms_db;
    let ref_crest = reference.1 - reference.0;
    let diff = (user_crest - ref_crest).clamp(-8.0, 8.0);
    // User more dynamic than reference -> compress a bit more, and vice versa.
    let thr = (thr - diff * 0.25).clamp(-40.0, -3.0);
    let ratio = (ratio + diff * 0.07).clamp(1.2, 2.5);
    (thr, ratio, attack, release)
}

/// Live input-level traffic light (Shawn: "live indicator telling me
/// the input is too high or too low and green when it's just right").
/// Hysteresis on every transition so it never flickers at a boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputLevel { NoSignal, TooQuiet, JustRight, TooHot }

pub fn classify_input(prev: InputLevel, peak_db: f32, rms_db: f32) -> InputLevel {
    if peak_db < -50.0 && rms_db < -55.0 { return InputLevel::NoSignal; }
    let hot = peak_db > -1.0 || rms_db > -12.0;
    let still_hot = peak_db > -2.5 || rms_db > -13.5;
    if hot || (prev == InputLevel::TooHot && still_hot) {
        return InputLevel::TooHot;
    }
    let quiet = rms_db < -32.0 && peak_db < -12.0;
    let still_quiet = rms_db < -29.0 && peak_db < -10.0;
    if quiet || (prev == InputLevel::TooQuiet && still_quiet) {
        return InputLevel::TooQuiet;
    }
    InputLevel::JustRight
}

#[cfg(test)]
mod input_level_tests {
    use super::{classify_input, InputLevel::*};
    #[test]
    fn traffic_light_states_and_hysteresis() {
        assert_eq!(classify_input(JustRight, 4.3, -8.0), TooHot);
        // Shawn screenshot: peaks at +1.8 dB must never read green,
        // whatever the previous state was.
        for prev in [NoSignal, TooQuiet, JustRight, TooHot] {
            assert_eq!(classify_input(prev, 1.8, -14.0), TooHot);
            assert_eq!(classify_input(prev, 0.5, -16.0), TooHot);
            assert_eq!(classify_input(prev, -0.5, -18.0), TooHot);
        }
        assert_eq!(classify_input(JustRight, -6.0, -18.0), JustRight);
        assert_eq!(classify_input(JustRight, -20.0, -38.0), TooQuiet);
        assert_eq!(classify_input(JustRight, -70.0, -70.0), NoSignal);
        assert_eq!(classify_input(TooHot, -1.8, -14.0), TooHot);
        assert_eq!(classify_input(TooHot, -4.0, -16.0), JustRight);
        assert_eq!(classify_input(TooQuiet, -11.0, -30.0), TooQuiet);
        assert_eq!(classify_input(TooQuiet, -8.0, -24.0), JustRight);
    }
}

/// Learning progress 0..1 for the progress bars (Shawn: "show a
/// progress bar so I can see when it's done"). Time-in-learning is
/// 70%, target stability 30% — matches the lock conditions
/// (elapsed >= min_secs AND stable >= 3 ticks AND analyzed), so
/// 100% only arrives when it can actually lock.
pub fn learn_progress(elapsed: f64, min_secs: f64, stable: u8,
                      analyzed: bool) -> f32 {
    if !analyzed { return 0.0; }
    let time = (elapsed / min_secs.max(1.0)).clamp(0.0, 1.0) as f32;
    let stab = (stable as f32 / 3.0).clamp(0.0, 1.0);
    (0.7 * time + 0.3 * stab).clamp(0.0, 1.0)
}

#[cfg(test)]
mod learn_progress_tests {
    use super::learn_progress;
    #[test]
    fn progress_fills_and_only_completes_when_lockable() {
        assert_eq!(learn_progress(0.0, 20.0, 0, true), 0.0);
        assert_eq!(learn_progress(10.0, 20.0, 0, true), 0.35);
        assert!(learn_progress(20.0, 20.0, 0, true) < 1.0);
        assert_eq!(learn_progress(20.0, 20.0, 3, true), 1.0);
        assert_eq!(learn_progress(60.0, 20.0, 3, false), 0.0);
    }
}

#[cfg(test)]
mod analyzer_mode_tests {
    use super::Spectrum;

    fn feed(mode: i32) -> Spectrum {
        let mut spec = Spectrum::new();
        spec.analyzer_mode = mode;
        // Stereo signal with real side content, ~0.5 s.
        for i in 0..24000 {
            let t = i as f32 / 48000.0;
            let l = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
            let r = 0.3 * (2.0 * std::f32::consts::PI * 1320.0 * t).sin();
            spec.push_stereo(l, r, 48000.0);
        }
        spec
    }

    #[test]
    fn only_selected_traces_update_band_curve_always_does() {
        let off = feed(0);
        let sum = feed(1);
        let lr = feed(2);
        let sm = feed(3);
        // Band curve identical whatever the analyzer mode.
        for spec in [&off, &sum, &lr, &sm] {
            assert_eq!(spec.band_db, sum.band_db);
            assert!(spec.frames > 0);
            // Sum/mid traces ride the band FFT: always warm.
            assert!(spec.live_modes[0].iter().any(|v| *v > -60.0));
            assert_eq!(spec.live_modes[3], spec.live_modes[0]);
            assert_eq!(spec.live_bins, spec.live_modes[0]);
        }
        // Unselected L/R/Side stay at the floor...
        for spec in [&off, &sum] {
            assert!(spec.live_modes[1].iter().all(|v| *v == -70.0));
            assert!(spec.live_modes[2].iter().all(|v| *v == -70.0));
            assert!(spec.live_modes[4].iter().all(|v| *v == -70.0));
        }
        // ...selected ones update, the other pair does not.
        assert!(lr.live_modes[1].iter().any(|v| *v > -60.0));
        assert!(lr.live_modes[2].iter().any(|v| *v > -60.0));
        assert!(lr.live_modes[4].iter().all(|v| *v == -70.0));
        assert!(sm.live_modes[4].iter().any(|v| *v > -60.0));
        assert!(sm.live_modes[1].iter().all(|v| *v == -70.0));
        assert!(sm.live_modes[2].iter().all(|v| *v == -70.0));
    }
}
