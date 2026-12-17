//! BS.1770 loudness: K-weighting, gated integrated, momentary/short-term,
//! true peak (4x oversampled estimate).

use crate::dsp::Biquad;

pub struct Loudness {
    sr: f32,
    shelf: [Biquad; 2],
    hp: [Biquad; 2],
    // 100 ms block energies for gating (ring, capped ~ 1 hour)
    blocks: Vec<f64>,
    block_sum: f64,
    block_count: usize,
    block_len: usize,
    // short-term (3 s) and momentary (400 ms) via block energies
    pub momentary: f32,
    pub short_term: f32,
    pub integrated: f32,
    pub recent_lufs: f32,
    pub true_peak_db: f32,
    prev: [f32; 2],
}

impl Loudness {
    pub fn new() -> Self {
        Self {
            sr: 48000.0,
            shelf: [Biquad::new(), Biquad::new()],
            hp: [Biquad::new(), Biquad::new()],
            blocks: Vec::new(), block_sum: 0.0, block_count: 0, block_len: 4800,
            momentary: -70.0, short_term: -70.0, integrated: -70.0,
            recent_lufs: -70.0,
            true_peak_db: -70.0, prev: [0.0; 2],
        }
    }
    pub fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        // K-weighting stage 1: high shelf +4 dB @ ~1680 Hz (approx of BS.1770 pre-filter)
        for b in &mut self.shelf { b.highshelf(sr, 1680.0, 0.707, 4.0); b.reset(); }
        // Stage 2: high-pass @ 38 Hz
        for b in &mut self.hp { b.highpass(sr, 38.0, 0.5); b.reset(); }
        self.block_len = (sr * 0.1) as usize;
        self.reset();
    }
    pub fn reset(&mut self) {
        self.blocks.clear();
        self.block_sum = 0.0; self.block_count = 0;
        self.momentary = -70.0; self.short_term = -70.0;
        self.integrated = -70.0; self.true_peak_db = -70.0;
        self.recent_lufs = -70.0;
        for b in &mut self.shelf { b.reset(); }
        for b in &mut self.hp { b.reset(); }
    }
    pub fn process(&mut self, frame: [f32; 2]) {
        // True peak estimate: 4x linear-interp oversample points.
        for ch in 0..2 {
            for t in [0.25f32, 0.5, 0.75, 1.0] {
                let v = (self.prev[ch] + (frame[ch] - self.prev[ch]) * t).abs();
                let db = 20.0 * (v + 1e-9).log10();
                if db > self.true_peak_db { self.true_peak_db = db; }
            }
        }
        self.prev = frame;
        let mut z = 0f64;
        for ch in 0..2 {
            let y = self.hp[ch].process(self.shelf[ch].process(frame[ch]));
            z += (y as f64) * (y as f64);
        }
        self.block_sum += z;
        self.block_count += 1;
        if self.block_count >= self.block_len {
            let mean = self.block_sum / self.block_count as f64;
            self.blocks.push(mean);
            if self.blocks.len() > 36000 { self.blocks.remove(0); }
            self.block_sum = 0.0; self.block_count = 0;
            self.update_readouts();
        }
    }
    fn lufs_of(mean_square: f64) -> f32 {
        if mean_square <= 0.0 { -70.0 } else { (-0.691 + 10.0 * mean_square.log10()) as f32 }
    }
    fn update_readouts(&mut self) {
        let n = self.blocks.len();
        let avg = |count: usize| -> f64 {
            let take = count.min(n);
            if take == 0 { return 0.0; }
            self.blocks[n - take..].iter().sum::<f64>() / take as f64
        };
        self.momentary = Self::lufs_of(avg(4));      // 400 ms
        self.short_term = Self::lufs_of(avg(30));    // 3 s
        self.recent_lufs = Self::lufs_of(avg(100));  // 10 s
        // Gated integrated: absolute gate -70, relative gate -10 LU.
        let abs: Vec<f64> = self.blocks.iter().cloned()
            .filter(|b| Self::lufs_of(*b) > -70.0).collect();
        if abs.is_empty() { self.integrated = -70.0; return; }
        let ungated = abs.iter().sum::<f64>() / abs.len() as f64;
        let rel_thresh = Self::lufs_of(ungated) - 10.0;
        let gated: Vec<f64> = abs.into_iter()
            .filter(|b| Self::lufs_of(*b) > rel_thresh).collect();
        if gated.is_empty() { self.integrated = Self::lufs_of(ungated); return; }
        self.integrated = Self::lufs_of(gated.iter().sum::<f64>() / gated.len() as f64);
    }
}

/// Absolute output gain for auto loudness: derived from the
/// snapshot base (gain at snapshot, integrated at snapshot), never
/// accumulated. Idempotent and bidirectional (turns down too).
pub fn auto_loudness_gain(base_gain: f32, base_integrated: f32,
                          target: f32) -> f32 {
    (base_gain + (target - base_integrated)).clamp(-24.0, 24.0)
}

#[cfg(test)]
mod tests {
    use super::auto_loudness_gain;
    #[test]
    fn auto_loudness_is_absolute_and_bidirectional() {
        // Song at -11.6 with +2.9 gain already applied, target -14:
        // absolute gain turns DOWN to +0.5, not up.
        assert!((auto_loudness_gain(2.9, -11.6, -14.0) - 0.5).abs() < 1e-4);
        // Idempotent: re-deriving from same base = same gain.
        assert_eq!(auto_loudness_gain(0.0, -20.0, -14.0),
                   auto_loudness_gain(0.0, -20.0, -14.0));
        // Quiet song turns up; loud song turns down.
        assert!(auto_loudness_gain(0.0, -20.0, -14.0) > 0.0);
        assert!(auto_loudness_gain(0.0, -8.0, -14.0) < 0.0);
        // Clamped.
        assert_eq!(auto_loudness_gain(20.0, -40.0, -6.0), 24.0);
    }
}
