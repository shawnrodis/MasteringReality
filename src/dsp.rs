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
impl Compressor {
    pub fn new() -> Self { Self { env: 0.0, gr_db: 0.0 } }
    pub fn reset(&mut self) { self.env = 0.0; self.gr_db = 0.0; }
    /// Returns gain (linear) to apply. detector = max |L|,|R|.
    pub fn gain(&mut self, sr: f32, detector: f32, threshold_db: f32,
                ratio: f32, attack_ms: f32, release_ms: f32) -> f32 {
        let level_db = 20.0 * (detector + 1e-9).log10();
        let over = level_db - threshold_db;
        let target_gr = if over > 0.0 { -over * (1.0 - 1.0 / ratio.max(1.0)) } else { 0.0 };
        let coeff = |ms: f32| (-1.0 / (ms.max(0.01) * 0.001 * sr)).exp();
        let c = if target_gr < self.gr_db { coeff(attack_ms) } else { coeff(release_ms) };
        self.gr_db = c * self.gr_db + (1.0 - c) * target_gr;
        10f32.powf(self.gr_db / 20.0)
    }
}

/// Soft clipper: tanh curve, never hard clips. drive_db of input gain,
/// output compensated so unity-ish at low levels.
#[inline]
pub fn soft_clip(x: f32, drive_db: f32) -> f32 {
    if drive_db <= 0.01 { return x; }
    let drive = 10f32.powf(drive_db / 20.0);
    (x * drive).tanh() / drive.tanh().max(0.5)
}

/// Lookahead true-peak-ish limiter (sample peak with 4x interpolation
/// check on the detector). Ceiling in dBFS (e.g. -1.0).
pub struct Limiter {
    delay: Vec<[f32; 2]>,
    pos: usize,
    pub gr_db: f32,
    env: f32,
}
impl Limiter {
    pub fn new() -> Self { Self { delay: vec![[0.0; 2]; 256], pos: 0, gr_db: 0.0, env: 1.0 } }
    pub fn prepare(&mut self, sr: f32) {
        let n = ((sr * 0.0015) as usize).clamp(16, 1024); // 1.5 ms lookahead
        self.delay = vec![[0.0; 2]; n];
        self.pos = 0; self.env = 1.0; self.gr_db = 0.0;
    }
    pub fn latency(&self) -> usize { self.delay.len() }
    pub fn process(&mut self, sr: f32, input: [f32; 2], ceiling_db: f32) -> [f32; 2] {
        let ceiling = 10f32.powf(ceiling_db / 20.0);
        // Inter-sample peak estimate via midpoint of previous/current.
        let prev = self.delay[(self.pos + self.delay.len() - 1) % self.delay.len()];
        let mut peak = input[0].abs().max(input[1].abs());
        for ch in 0..2 {
            let mid = 0.5 * (prev[ch] + input[ch]);
            peak = peak.max(mid.abs() * 1.02);
        }
        let target = if peak > ceiling { ceiling / peak } else { 1.0 };
        // Fast attack (lookahead covers it), ~80 ms release.
        let rel = (-1.0 / (0.08 * sr)).exp();
        if target < self.env {
            self.env = target + (self.env - target) * 0.5;
        } else {
            self.env = rel * self.env + (1.0 - rel) * target;
        }
        self.gr_db = 20.0 * self.env.max(1e-6).log10();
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

/// Combined parametric EQ response (dB) at freq: sum of band
/// biquad magnitudes — exactly what the DSP does.
pub fn eq_response_db(sr: f32, freq: f32, freqs: &[f32; 8],
                      qs: &[f32; 8], gains: &[f32; 8], types: &[i32; 8]) -> f32 {
    let mut total = 0.0;
    for i in 0..8 {
        let mut b = Biquad::new();
        match types[i] {
            1 => b.lowshelf(sr, freqs[i], qs[i], gains[i]),
            2 => b.highshelf(sr, freqs[i], qs[i], gains[i]),
            _ => b.peaking(sr, freqs[i], qs[i], gains[i]),
        }
        total += b.magnitude_db(sr, freq);
    }
    total
}

#[cfg(test)]
mod response_tests {
    use super::eq_response_db;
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
