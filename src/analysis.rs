//! Spectral analysis for reference curve matching + auto suggestions,
//! and reference file decoding (MP3/WAV/FLAC via symphonia).

use rustfft::{num_complex::Complex, FftPlanner};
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
    /// Live analyzer trace: 64 log-spaced bins 40 Hz-16 kHz, dB,
    /// smoothed (fast attack, slow release). Display only.
    pub live_bins: [f32; 64],
    pub frames: u64,
    planner: FftPlanner<f32>,
    window: Vec<f32>,
}

impl Spectrum {
    pub fn new() -> Self {
        let window = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos())
            .collect();
        Self {
            buffer: vec![0.0; FFT_SIZE], pos: 0, filled: 0, since_fft: 0,
            band_db: [0.0; EQ_BANDS], live_bins: [-70.0; 64], frames: 0,
            planner: FftPlanner::new(), window,
        }
    }
    pub fn reset(&mut self) {
        self.band_db = [0.0; EQ_BANDS];
        self.live_bins = [-70.0; 64];
        self.frames = 0; self.filled = 0; self.pos = 0; self.since_fft = 0;
    }
    pub fn push(&mut self, mono: f32, sr: f32) {
        self.buffer[self.pos] = mono;
        self.pos = (self.pos + 1) % FFT_SIZE;
        self.filled = (self.filled + 1).min(FFT_SIZE);
        self.since_fft += 1;
        if self.filled >= FFT_SIZE && self.since_fft >= 4096 {
            self.since_fft = 0;
            self.analyze(sr);
        }
    }
    fn analyze(&mut self, sr: f32) {
        let fft = self.planner.plan_fft_forward(FFT_SIZE);
        let mut buf: Vec<Complex<f32>> = (0..FFT_SIZE)
            .map(|i| {
                let s = self.buffer[(self.pos + i) % FFT_SIZE];
                Complex::new(s * self.window[i], 0.0)
            })
            .collect();
        fft.process(&mut buf);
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
        for (bin, c) in buf.iter().enumerate().take(FFT_SIZE / 2) {
            let f = bin as f32 * bin_hz;
            if f < edges[0] || f > edges[EQ_BANDS] { continue; }
            let mag2 = (c.norm_sqr()) as f64;
            for b in 0..EQ_BANDS {
                if f >= edges[b] && f < edges[b + 1] {
                    sums[b] += mag2; counts[b] += 1; break;
                }
            }
        }
        // Live analyzer bins (before the silence skip so the trace
        // falls to the floor in quiet parts).
        {
            let mut peak = [-70.0f32; 64];
            for (bin, c) in buf.iter().enumerate().take(FFT_SIZE / 2) {
                let f = bin as f32 * bin_hz;
                if !(40.0..=16000.0).contains(&f) { continue; }
                let t = (f.ln() - 40f32.ln()) / (16000f32.ln() - 40f32.ln());
                let idx = ((t * 64.0) as usize).min(63);
                let db = 20.0 * (c.norm() / FFT_SIZE as f32 * 4.0 + 1e-9).log10();
                if db > peak[idx] { peak[idx] = db; }
            }
            for i in 0..64 {
                let target = peak[i].clamp(-70.0, 6.0);
                // Fast attack, slow release.
                self.live_bins[i] = if target > self.live_bins[i] {
                    self.live_bins[i] + (target - self.live_bins[i]) * 0.7
                } else {
                    self.live_bins[i] + (target - self.live_bins[i]) * 0.18
                };
            }
        }
        // Skip near-silent frames so intros/silence don't skew the curve.
        let total: f64 = sums.iter().sum();
        if total < 1e-4 { return; }
        for b in 0..EQ_BANDS {
            if counts[b] > 0 {
                let db = 10.0 * (sums[b] / counts[b] as f64 + 1e-12).log10();
                // Running average in dB domain.
                self.band_db[b] = if self.frames == 0 {
                    db
                } else {
                    self.band_db[b] + (db - self.band_db[b]) / (self.frames as f64 + 1.0)
                };
            }
        }
        self.frames += 1;
    }
    /// Curve normalized so the 1 kHz band = 0 dB (shape only).
    pub fn normalized(&self) -> [f32; EQ_BANDS] {
        let ref_db = self.band_db[3];
        let mut out = [0f32; EQ_BANDS];
        for i in 0..EQ_BANDS { out[i] = (self.band_db[i] - ref_db) as f32; }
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
    let mut samples: Vec<[f32; 2]> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id { continue; }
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
            Err(_) => continue,
        }
        if samples.len() > (sr as usize) * 60 * 15 { break; } // cap 15 min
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

/// Suggested corrective EQ gains (dB per band), capped.
pub fn suggest_eq(input: &[f32; EQ_BANDS], reference: &[f32; EQ_BANDS]) -> [f32; EQ_BANDS] {
    let mut out = [0f32; EQ_BANDS];
    for i in 0..EQ_BANDS {
        out[i] = (reference[i] - input[i]).clamp(-4.0, 4.0);
    }
    out
}

/// Band dynamics stats for multiband auto-suggest.
#[derive(Clone, Copy, Default)]
pub struct BandStats {
    pub peak_db: f32,
    pub rms_db: f32,
    sum_sq: f64,
    count: u64,
}
impl BandStats {
    pub fn push(&mut self, x: f32) {
        let a = x.abs();
        let db = 20.0 * (a + 1e-9).log10();
        if db > self.peak_db || self.count == 0 { self.peak_db = db; }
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
