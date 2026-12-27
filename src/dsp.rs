//! DSP building blocks: biquads, compressors, soft clipper, limiter.

use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
pub struct Biquad {
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
    x1: f32, x2: f32, y1: f32, y2: f32,
}

impl Biquad {
    pub fn new() -> Self { Self { b0: 1.0, ..Default::default() } }
    fn set(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        self.b0 = b0 / a0; self.b1 = b1 / a0; self.b2 = b2 / a0;
        self.a1 = a1 / a0; self.a2 = a2 / a0;
    }
    pub fn highpass(&mut self, sr: f32, freq: f32, q: f32) {
        let w = 2.0 * PI * freq / sr;
        let (s, c) = (w.sin(), w.cos());
        let alpha = s / (2.0 * q);
        self.set((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0,
                 1.0 + alpha, -2.0 * c, 1.0 - alpha);
    }
    pub fn lowpass(&mut self, sr: f32, freq: f32, q: f32) {
        let w = 2.0 * PI * freq / sr;
        let (s, c) = (w.sin(), w.cos());
        let alpha = s / (2.0 * q);
        self.set((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0,
                 1.0 + alpha, -2.0 * c, 1.0 - alpha);
    }
    pub fn peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq / sr;
        let (s, c) = (w.sin(), w.cos());
        let alpha = s / (2.0 * q);
        self.set(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a,
                 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a);
    }
    pub fn lowshelf(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq / sr;
        let (s, c) = (w.sin(), w.cos());
        let alpha = s / (2.0 * q);
        let sq = 2.0 * a.sqrt() * alpha;
        self.set(a * ((a + 1.0) - (a - 1.0) * c + sq),
                 2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                 a * ((a + 1.0) - (a - 1.0) * c - sq),
                 (a + 1.0) + (a - 1.0) * c + sq,
                 -2.0 * ((a - 1.0) + (a + 1.0) * c),
                 (a + 1.0) + (a - 1.0) * c - sq);
    }
    pub fn highshelf(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq / sr;
        let (s, c) = (w.sin(), w.cos());
        let alpha = s / (2.0 * q);
        let sq = 2.0 * a.sqrt() * alpha;
        self.set(a * ((a + 1.0) + (a - 1.0) * c + sq),
                 -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                 a * ((a + 1.0) + (a - 1.0) * c - sq),
                 (a + 1.0) - (a - 1.0) * c + sq,
                 2.0 * ((a - 1.0) - (a + 1.0) * c),
                 (a + 1.0) - (a - 1.0) * c - sq);
    }
    pub fn notch(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        // Peaking with high Q gives a deep narrow cut like Shawn's room notch.
        self.peaking(sr, freq, q, gain_db);
    }
    pub fn allpass(&mut self, sr: f32, freq: f32, q: f32) {
        let w = 2.0 * PI * freq / sr;
        let (s, c) = (w.sin(), w.cos());
        let alpha = s / (2.0 * q);
        self.set(1.0 - alpha, -2.0 * c, 1.0 + alpha,
                 1.0 + alpha, -2.0 * c, 1.0 - alpha);
    }
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1; self.x1 = x;
        self.y2 = self.y1; self.y1 = y;
        y
    }
    pub fn reset(&mut self) { self.x1 = 0.0; self.x2 = 0.0; self.y1 = 0.0; self.y2 = 0.0; }
    /// Copy coefficients only (state untouched): stereo pairs
    /// share coefficients, so compute once and copy instead of
    /// redoing the trig/powf for the second channel. Exact same
    /// coefficients as recomputing with the same inputs.
    pub fn copy_coeffs_from(&mut self, other: &Biquad) {
        self.b0 = other.b0; self.b1 = other.b1; self.b2 = other.b2;
        self.a1 = other.a1; self.a2 = other.a2;
    }
    /// Magnitude response in dB at freq (for the parametric curve:
    /// displayed response must equal actual DSP response).
    pub fn magnitude_db(&self, sr: f32, freq: f32) -> f32 {
        let w = 2.0 * PI * freq / sr;
        let (c1, s1) = (w.cos(), -w.sin());
        let (c2, s2) = ((2.0 * w).cos(), -(2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = self.b1 * s1 + self.b2 * s2;
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = self.a1 * s1 + self.a2 * s2;
        let mag = ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-18)).sqrt();
        20.0 * (mag + 1e-12).log10()
    }
}

/// Stereo pair of identical biquads.
#[derive(Clone, Copy)]
pub struct StereoBiquad(pub [Biquad; 2]);
impl StereoBiquad {
    pub fn new() -> Self { Self([Biquad::new(), Biquad::new()]) }
    pub fn reset(&mut self) { self.0.iter_mut().for_each(|b| b.reset()); }
}

/// Feed-forward compressor with stereo-linked detector.
#[derive(Clone)]
pub struct Compressor {
    pub env: f32,
    pub gr_db: f32,
}
/// Per-block compressor coefficients: attack/release exp() and
/// the ratio slope depend only on parameters + sample rate, so
/// they are computed once per block instead of per sample.
/// Same values, same gain curve.
#[derive(Clone, Copy)]
pub struct CompCoeffs {
    threshold_db: f32,
    slope: f32,
    attack_c: f32,
    release_c: f32,
}

impl Compressor {
    pub fn new() -> Self { Self { env: 0.0, gr_db: 0.0 } }
    pub fn reset(&mut self) { self.env = 0.0; self.gr_db = 0.0; }
    pub fn coeffs(sr: f32, threshold_db: f32, ratio: f32,
                  attack_ms: f32, release_ms: f32) -> CompCoeffs {
        let coeff = |ms: f32| (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp();
        CompCoeffs {
            threshold_db,
            slope: 1.0 - 1.0 / ratio.max(1.0),
            attack_c: coeff(attack_ms),
            release_c: coeff(release_ms),
        }
    }
    /// Returns gain (linear) to apply. detector = max |L|,|R|.
    pub fn gain_with(&mut self, detector: f32, c: &CompCoeffs) -> f32 {
        let level_db = 20.0 * (detector + 1e-9).log10();
        let over = level_db - c.threshold_db;
        let target_gr = if over > 0.0 { -over * c.slope } else { 0.0 };
        let coeff = if target_gr < self.gr_db { c.attack_c } else { c.release_c };
        self.gr_db = coeff * self.gr_db + (1.0 - coeff) * target_gr;
        10f32.powf(self.gr_db / 20.0)
    }
    pub fn gain(&mut self, sr: f32, detector: f32, threshold_db: f32,
                ratio: f32, attack_ms: f32, release_ms: f32) -> f32 {
        let c = Self::coeffs(sr, threshold_db, ratio, attack_ms, release_ms);
        self.gain_with(detector, &c)
    }
}

/// Soft clipper: tanh curve, never hard clips. drive_db of input gain,
/// output compensated so unity-ish at low levels.
#[inline]
pub fn soft_clip(x: f32, drive_db: f32) -> f32 {
    if drive_db <= 0.01 { return x; }
    let drive = 10f32.powf(drive_db / 20.0);
    soft_clip_prepared(x, drive, drive.tanh().max(0.5))
}

/// Soft clip with per-block drive/denominator (was a powf and
/// a tanh per channel per sample for constants).
#[inline]
pub fn soft_clip_prepared(x: f32, drive: f32, denom: f32) -> f32 {
    (x * drive).tanh() / denom
}

/// Lookahead true-peak-ish limiter (sample peak with 4x interpolation
/// check on the detector). Ceiling in dBFS (e.g. -1.0).
pub struct Limiter {
    delay: Vec<[f32; 2]>,
    pos: usize,
    env: f32,
}
impl Limiter {
    pub fn new() -> Self { Self { delay: vec![[0.0; 2]; 256], pos: 0, env: 1.0 } }
    pub fn prepare(&mut self, sr: f32) {
        let n = ((sr * 0.0015) as usize).clamp(16, 1024); // 1.5 ms lookahead
        self.delay = vec![[0.0; 2]; n];
        self.pos = 0; self.env = 1.0;
    }
    pub fn latency(&self) -> usize { self.delay.len() }
    /// Gain reduction in dB, computed when read for the meter
    /// (was a log10 per sample for a value only shown per block).
    pub fn gr_db(&self) -> f32 {
        20.0 * self.env.max(1e-6).log10()
    }
    pub fn process(&mut self, sr: f32, input: [f32; 2], ceiling_db: f32) -> [f32; 2] {
        let ceiling = 10f32.powf(ceiling_db / 20.0);
        let rel = (-1.0 / (0.08 * sr)).exp();
        self.process_prepared(input, ceiling, rel)
    }
    /// Limiter with per-block ceiling/release (constants that
    /// were a powf + exp per sample).
    pub fn process_prepared(&mut self, input: [f32; 2],
                            ceiling: f32, rel: f32) -> [f32; 2] {
        // Inter-sample peak estimate via midpoint of previous/current.
        let prev = self.delay[(self.pos + self.delay.len() - 1) % self.delay.len()];
        let mut peak = input[0].abs().max(input[1].abs());
        for ch in 0..2 {
            let mid = 0.5 * (prev[ch] + input[ch]);
            peak = peak.max(mid.abs() * 1.02);
        }
        let target = if peak > ceiling { ceiling / peak } else { 1.0 };
        // Fast attack (lookahead covers it), ~80 ms release.
        if target < self.env {
            self.env = target + (self.env - target) * 0.5;
        } else {
            self.env = rel * self.env + (1.0 - rel) * target;
        }
        let out = self.delay[self.pos];
        self.delay[self.pos] = input;
        self.pos = (self.pos + 1) % self.delay.len();
        // Final safety: soft-knee cap so output never exceeds ceiling.
        let cap = |x: f32| {
            let y = x * self.env;
            if y.abs() > ceiling { ceiling * (y / ceiling).tanh() } else { y }
        };
        [cap(out[0]), cap(out[1])]
    }
}

/// The 8 EQ band biquads for a parameter set. Building these
/// is the expensive part (powf/sin/cos per band); callers that
/// evaluate the response at many frequencies (the editor curve,
/// ~169 points per frame) build once and reuse.
pub fn eq_bands(sr: f32, freqs: &[f32; 8], qs: &[f32; 8],
                gains: &[f32; 8], types: &[i32; 8]) -> [Biquad; 8] {
    std::array::from_fn(|i| {
        let mut b = Biquad::new();
        match types[i] {
            1 => b.lowshelf(sr, freqs[i], qs[i], gains[i]),
            2 => b.highshelf(sr, freqs[i], qs[i], gains[i]),
            _ => b.peaking(sr, freqs[i], qs[i], gains[i]),
        }
        b
    })
}

/// Combined response (dB) of prebuilt bands at freq: sum of
/// band magnitudes — exactly what the DSP does.
pub fn eq_response_of(bands: &[Biquad; 8], sr: f32, freq: f32) -> f32 {
    bands.iter().map(|b| b.magnitude_db(sr, freq)).sum()
}

/// Combined parametric EQ response (dB) at freq: sum of band
/// biquad magnitudes — exactly what the DSP does.
pub fn eq_response_db(sr: f32, freq: f32, freqs: &[f32; 8],
                      qs: &[f32; 8], gains: &[f32; 8], types: &[i32; 8]) -> f32 {
    eq_response_of(&eq_bands(sr, freqs, qs, gains, types), sr, freq)
}

#[cfg(test)]
mod response_tests {
    use super::{eq_bands, eq_response_db, eq_response_of, soft_clip, soft_clip_prepared,
                Compressor, Limiter};

    #[test]
    fn prepared_paths_match_per_sample_wrappers_exactly() {
        // Compressor: per-block coeffs vs recomputing per sample.
        let (mut a, mut b) = (Compressor::new(), Compressor::new());
        let coeffs = Compressor::coeffs(48000.0, -18.0, 2.5, 10.0, 200.0);
        for i in 0..4800 {
            let det = 0.5 + 0.4 * (i as f32 * 0.01).sin();
            let ga = a.gain(48000.0, det, -18.0, 2.5, 10.0, 200.0);
            let gb = b.gain_with(det, &coeffs);
            assert_eq!(ga, gb);
        }
        assert_eq!(a.gr_db, b.gr_db);
        // Limiter: prepared ceiling/release vs per-sample.
        let (mut la, mut lb) = (Limiter::new(), Limiter::new());
        la.prepare(48000.0); lb.prepare(48000.0);
        let ceiling = 10f32.powf(-1.0 / 20.0);
        let rel = (-1.0 / (0.08 * 48000.0f32)).exp();
        for i in 0..4800 {
            let x = [1.2 * (i as f32 * 0.05).sin(),
                     1.1 * (i as f32 * 0.03).cos()];
            assert_eq!(la.process(48000.0, x, -1.0),
                       lb.process_prepared(x, ceiling, rel));
        }
        assert_eq!(la.gr_db(), lb.gr_db());
        // Soft clip prepared vs wrapper.
        let drive = 10f32.powf(6.0 / 20.0);
        for i in -20..=20 {
            let x = i as f32 * 0.1;
            assert_eq!(soft_clip(x, 6.0),
                       soft_clip_prepared(x, drive, drive.tanh().max(0.5)));
        }
    }
    #[test]
    fn prebuilt_bands_match_eq_response_db_exactly() {
        let freqs = [60.0, 150.0, 400.0, 1000.0, 2500.0, 5000.0, 8000.0, 12000.0];
        let qs = [0.7, 0.9, 1.0, 1.0, 1.0, 1.1, 1.1, 0.7];
        let types = [1, 0, 0, 0, 0, 0, 0, 2];
        let gains = [3.0, -2.0, 1.5, 6.0, -4.0, 2.0, -1.0, 2.5];
        let bands = eq_bands(48000.0, &freqs, &qs, &gains, &types);
        for f in [30.0, 60.0, 250.0, 1000.0, 4000.0, 12000.0, 18000.0] {
            assert_eq!(eq_response_of(&bands, 48000.0, f),
                       eq_response_db(48000.0, f, &freqs, &qs, &gains, &types));
        }
    }
    #[test]
    fn copied_coeffs_match_recomputed_and_keep_state() {
        // Reference: coefficients computed directly.
        let mut reference = super::Biquad::new();
        reference.peaking(48000.0, 1000.0, 1.0, 6.0);
        // Copied: same coefficients via copy_coeffs_from.
        let mut copied = super::Biquad::new();
        copied.copy_coeffs_from(&reference);
        for i in 0..200 {
            let x = (i as f32 * 0.07).cos();
            assert_eq!(reference.process(x), copied.process(x));
        }
        // State is preserved across a coefficient copy: a filter
        // with history keeps that history (output differs from a
        // fresh filter with the same coefficients).
        let mut warm = super::Biquad::new();
        warm.peaking(48000.0, 1000.0, 1.0, 6.0);
        for i in 0..100 { warm.process((i as f32 * 0.1).sin()); }
        let mut fresh = super::Biquad::new();
        fresh.copy_coeffs_from(&warm);
        assert_ne!(warm.process(0.5), fresh.process(0.5));
    }
    #[test]
    fn displayed_response_matches_dsp() {
        let freqs = [60.0, 150.0, 400.0, 1000.0, 2500.0, 5000.0, 8000.0, 12000.0];
        let qs = [0.7, 0.9, 1.0, 1.0, 1.0, 1.1, 1.1, 0.7];
        let types = [1, 0, 0, 0, 0, 0, 0, 2];
        // Flat when gains zero.
        assert!(eq_response_db(48000.0, 1000.0, &freqs, &qs, &[0.0; 8], &types).abs() < 0.01);
        // +6 dB bell at 1k: ~+6 at center, ~0 far away.
        let mut gains = [0.0; 8]; gains[3] = 6.0;
        let center = eq_response_db(48000.0, 1000.0, &freqs, &qs, &gains, &types);
        assert!((center - 6.0).abs() < 0.3, "center {center}");
        assert!(eq_response_db(48000.0, 60.0, &freqs, &qs, &gains, &types).abs() < 0.5);
        // Low shelf +4: lows up, highs flat.
        let mut gains = [0.0; 8]; gains[0] = 4.0;
        assert!(eq_response_db(48000.0, 30.0, &freqs, &qs, &gains, &types) > 3.0);
        assert!(eq_response_db(48000.0, 10000.0, &freqs, &qs, &gains, &types).abs() < 0.5);
    }
}
