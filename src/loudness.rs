//! BS.1770 loudness: K-weighting, gated integrated, momentary/short-term,
//! true peak (4x oversampled estimate).

use crate::dsp::Biquad;
use std::collections::VecDeque;

pub struct Loudness {
    sr: f32,
    shelf: [Biquad; 2],
    hp: [Biquad; 2],
    // 100 ms block energies for gating (ring, capped ~ 1 hour)
    blocks: VecDeque<f64>,
    block_sum: f64,
    block_count: usize,
    block_len: usize,
    // short-term (3 s) and momentary (400 ms) via block energies
    pub momentary: f32,
    pub short_term: f32,
    pub integrated: f32,
    pub recent_lufs: f32,
    pub true_peak_db: f32,
    true_peak_lin: f32,
    prev: [f32; 2],
}

impl Loudness {
    pub fn new() -> Self {
        Self {
            sr: 48000.0,
            shelf: [Biquad::new(), Biquad::new()],
            hp: [Biquad::new(), Biquad::new()],
            blocks: VecDeque::new(), block_sum: 0.0, block_count: 0, block_len: 4800,
            momentary: -70.0, short_term: -70.0, integrated: -70.0,
            recent_lufs: -70.0,
            true_peak_db: -70.0, true_peak_lin: 0.0, prev: [0.0; 2],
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
        self.true_peak_lin = 0.0;
        self.recent_lufs = -70.0;
        for b in &mut self.shelf { b.reset(); }
        for b in &mut self.hp { b.reset(); }
    }
    pub fn process(&mut self, frame: [f32; 2]) {
        // True peak estimate: 4x linear-interp oversample points.
        // Linear-domain max, dB only on a new peak (was 8 log10
        // per sample); true_peak_db keeps the same value.
        for ch in 0..2 {
            for t in [0.25f32, 0.5, 0.75, 1.0] {
                let v = (self.prev[ch] + (frame[ch] - self.prev[ch]) * t).abs();
                if v > self.true_peak_lin {
                    self.true_peak_lin = v;
                    let db = 20.0 * (v + 1e-9).log10();
                    if db > self.true_peak_db { self.true_peak_db = db; }
                }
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
            self.blocks.push_back(mean);
            // Ring cap ~1 hour; pop_front is O(1) (Vec::remove(0)
            // shifted up to 36000 entries every 100 ms).
            if self.blocks.len() > 36000 { self.blocks.pop_front(); }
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
            self.blocks.iter().skip(n - take).sum::<f64>() / take as f64
        };
        self.momentary = Self::lufs_of(avg(4));      // 400 ms
        self.short_term = Self::lufs_of(avg(30));    // 3 s
        self.recent_lufs = Self::lufs_of(avg(100));  // 10 s
        // Gated integrated: absolute gate -70 LUFS, relative
        // gate -10 LU. Done in the linear (mean-square) domain
        // with no allocation: lufs(ms) > -70  <=>  ms > 10^-6.9309,
        // and lufs(ms) > lufs(ungated) - 10  <=>  ms > ungated/10.
        // (Was two Vec allocations and a log10 per stored block —
        // up to 36000 — every 100 ms on the audio thread.)
        const ABS_GATE_MS: f64 = 1.1724653045822981e-7; // 10^((-70+0.691)/10)
        let (mut sum, mut count) = (0f64, 0usize);
        for b in &self.blocks {
            if *b > ABS_GATE_MS { sum += b; count += 1; }
        }
        if count == 0 { self.integrated = -70.0; return; }
        let ungated = sum / count as f64;
        let rel_gate_ms = ungated / 10.0;
        let (mut gsum, mut gcount) = (0f64, 0usize);
        for b in &self.blocks {
            if *b > ABS_GATE_MS && *b > rel_gate_ms {
                gsum += b; gcount += 1;
            }
        }
        if gcount == 0 { self.integrated = Self::lufs_of(ungated); return; }
        self.integrated = Self::lufs_of(gsum / gcount as f64);
    }
}

/// Auto-loudness controller with memory (Shawn bug, reported three
/// times: "gain still keeps going up every time I press auto
/// loudness" + "seems to turn itself off and then turning it back
/// on makes the gain go up").
///
/// Why the previous snapshot formula stacked: the snapshot base was
/// cleared on disengage, and integrated loudness is a whole-song
/// average measured AFTER the output gain, so it barely moves when
/// gain changes. Every re-engagement re-added (target - integrated)
/// on top of gain already applied.
///
/// This controller never derives gain from integrated. It is a slow
/// integral controller on recent (10 s, post-chain) loudness:
/// small bounded steps, deadband at target, and — critically —
/// its state (last step time, last gain it set, measurement at
/// last step) PERSISTS across toggle cycles. Engaging changes
/// nothing instantly; at target it changes nothing ever; repeated
/// ON/OFF cycles cannot stack because steps are rate-limited and
/// require the measurement to have moved since the last step
/// (stale/frozen measurement while paused = no stepping).
#[derive(Clone, Debug, Default)]
pub struct LoudnessController {
    /// Time (editor clock, seconds) of the last gain step.
    pub last_step: f64,
    /// Last output-gain value this controller set (None = never).
    pub last_set_gain: Option<f32>,
    /// Recent-loudness measurement at the last step.
    pub last_measured: Option<f32>,
    /// Total gain this controller has applied (memory).
    pub auto_applied: f32,
    /// Consecutive manual-touch detections (sustained check).
    pub manual_hits: u8,
    /// Learn-then-lock (Shawn's chosen design): engage -> learns
    /// during playthrough -> locks fixed gain and switches itself
    /// OFF. Render uses the locked gain; re-engaging re-learns
    /// idempotently (memory above is never reset).
    pub learning: bool,
    pub locked_gain: Option<f32>,
    /// Seconds of active audio accumulated while learning.
    pub active_time: f64,
    last_tick: f64,
    /// Consecutive control ticks already within deadband.
    stable_ticks: u8,
}

/// What the editor should do after a controller tick.
#[derive(Debug, PartialEq)]
pub enum LoudAction {
    None,
    SetGain(f32),
    /// Settled: lock this gain, switch auto loudness OFF.
    Lock(f32),
    /// Ceiling-limited below target and soft-clip-to-target is
    /// on: raise soft-clip drive to this value instead of gain.
    SetClip(f32),
}

impl LoudnessController {
    pub const STEP_INTERVAL: f64 = 2.0;
    pub const DEADBAND: f32 = 0.3;
    pub const MAX_STEP: f32 = 0.4;
    /// Soft-clip-to-target: drive step and cap (dB). Cap matches
    /// the advisor guardrail; never hard clipping (tanh stage).
    pub const CLIP_STEP: f32 = 0.2;
    pub const CLIP_MAX: f32 = 6.0;

    /// One control tick. Returns Some(new_gain) to apply, or None
    /// to leave the gain exactly as it is. `recent` is post-chain
    /// 10 s loudness; `short_term` gates on active audio.
    pub fn step(&mut self, now: f64, recent: f32, short_term: f32,
                target: f32, current_gain: f32) -> Option<f32> {
        // No active audio / no measurement: never chase silence.
        if recent <= -50.0 || short_term <= -50.0 { return None; }
        // Rate limit persists across toggle cycles.
        if now - self.last_step < Self::STEP_INTERVAL { return None; }
        let err = target - recent;
        // At target: engaging must change NOTHING.
        if err.abs() <= Self::DEADBAND { return None; }
        // Stale measurement guard: if we stepped and the
        // measurement has not moved at all since, it does not yet
        // reflect our gain (paused host, frozen meter) — stepping
        // again on it is exactly how gain stacked. Wait for fresh
        // measurement.
        if let Some(prev) = self.last_measured {
            if (recent - prev).abs() < 0.01 { return None; }
        }
        let delta = (err * 0.4).clamp(-Self::MAX_STEP, Self::MAX_STEP);
        let new_gain = (current_gain + delta).clamp(-24.0, 24.0);
        self.last_step = now;
        self.last_set_gain = Some(new_gain);
        self.last_measured = Some(recent);
        self.auto_applied += new_gain - current_gain;
        Some(new_gain)
    }

    /// Start (or restart) learning. Gain memory persists, so
    /// re-learning can never stack on gain already applied.
    pub fn begin_learning(&mut self) {
        self.learning = true;
        self.active_time = 0.0;
        self.stable_ticks = 0;
        self.last_tick = 0.0;
    }

    /// Learning tick: step toward target; when settled (enough
    /// active-audio analysis AND error within deadband for
    /// consecutive ticks) lock the gain.
    /// `clip_to_target`: soft-clip-to-target toggle is on AND
    /// the limiter is ceiling-limiting (editor passes GR < -1).
    /// `clip_drive`: current drive dB. When below target and
    /// ceiling-limited, a clip step replaces the gain step for
    /// that tick — more gain would only hit the limiter harder.
    pub fn tick(&mut self, now: f64, recent: f32, short_term: f32,
                target: f32, current_gain: f32,
                clip_to_target: bool, clip_drive: f32) -> LoudAction {
        if self.last_tick > 0.0 && short_term > -50.0 && recent > -50.0 {
            self.active_time += (now - self.last_tick).min(1.0);
        }
        self.last_tick = now;
        if clip_to_target && clip_drive < Self::CLIP_MAX
            && recent > -50.0 && short_term > -50.0
            && target - recent > Self::DEADBAND
            && now - self.last_step >= Self::STEP_INTERVAL
            && self.last_measured
                .map(|prev| (recent - prev).abs() >= 0.01)
                .unwrap_or(true) {
            self.last_step = now;
            self.last_measured = Some(recent);
            self.stable_ticks = 0;
            return LoudAction::SetClip(
                (clip_drive + Self::CLIP_STEP).min(Self::CLIP_MAX));
        }
        if let Some(g) = self.step(now, recent, short_term, target, current_gain) {
            self.stable_ticks = 0;
            return LoudAction::SetGain(g);
        }
        // No step taken: count stability only on control-interval
        // boundaries with active audio and error in deadband.
        if short_term > -50.0 && recent > -50.0
            && (target - recent).abs() <= Self::DEADBAND
            && now - self.last_step >= Self::STEP_INTERVAL {
            self.stable_ticks = self.stable_ticks.saturating_add(1);
            self.last_step = now; // pace stability counting
            if self.active_time >= 15.0 && self.stable_ticks >= 3 {
                self.learning = false;
                self.locked_gain = Some(current_gain);
                return LoudAction::Lock(current_gain);
            }
        }
        LoudAction::None
    }

    /// Manual-touch detection that ignores our own changes.
    /// The DAW applies parameter sets with lag, so right after we
    /// set the gain, value() still reads the old value — the old
    /// detector (tolerance 0.08, no grace) read that as a manual
    /// touch and disengaged itself (Shawn: "seems to turn itself
    /// off"). Now: grace period after our own set, wider
    /// tolerance, and the mismatch must persist across checks.
    /// Returns true only on a sustained external change.
    pub fn manual_touch(&mut self, now: f64, current_gain: f32) -> bool {
        let Some(expected) = self.last_set_gain else { return false };
        if now - self.last_step < 2.5 {
            self.manual_hits = 0;
            return false; // grace: host echo of our own set
        }
        if (current_gain - expected).abs() > 0.15 {
            self.manual_hits = self.manual_hits.saturating_add(1);
            if self.manual_hits >= 3 {
                self.manual_hits = 0;
                return true;
            }
        } else {
            self.manual_hits = 0;
        }
        false
    }

    /// Learning progress 0..1 (bar UI): active-audio time is 70%,
    /// deadband stability 30%; locked = 100%.
    pub fn progress(&self) -> f32 {
        if self.locked_gain.is_some() && !self.learning { return 1.0; }
        if !self.learning { return 0.0; }
        let time = (self.active_time / 15.0).clamp(0.0, 1.0) as f32;
        let stab = (self.stable_ticks as f32 / 3.0).clamp(0.0, 1.0);
        (0.7 * time + 0.3 * stab).clamp(0.0, 1.0)
    }

    /// Adopt an externally-set gain (preset load while engaged)
    /// without treating it as a manual touch or losing memory.
    pub fn adopt(&mut self, gain: f32) {
        self.last_set_gain = Some(gain);
        if self.locked_gain.is_some() { self.locked_gain = Some(gain); }
        self.manual_hits = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::{LoudAction, Loudness, LoudnessController};

    #[test]
    fn linear_gates_match_naive_lufs_gating() {
        // Deterministic varying-level signal, 30 s: gated
        // integrated from the linear-domain code must match a
        // naive per-block LUFS gating of the same blocks.
        let mut loud = Loudness::new();
        loud.prepare(48000.0);
        let mut seed = 0x12345678u32;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 9) as f32 / (1 << 23) as f32 - 1.0
        };
        for i in 0..48000 * 30 {
            let level = if (i / 48000) % 3 == 0 { 0.02 } else { 0.4 };
            loud.process([rnd() * level, rnd() * level]);
        }
        let blocks: Vec<f64> = loud.blocks.iter().cloned().collect();
        let abs: Vec<f64> = blocks.iter().cloned()
            .filter(|b| Loudness::lufs_of(*b) > -70.0).collect();
        let ungated = abs.iter().sum::<f64>() / abs.len() as f64;
        let rel = Loudness::lufs_of(ungated) - 10.0;
        let gated: Vec<f64> = abs.into_iter()
            .filter(|b| Loudness::lufs_of(*b) > rel).collect();
        let expect = Loudness::lufs_of(
            gated.iter().sum::<f64>() / gated.len() as f64);
        assert!((loud.integrated - expect).abs() < 0.01,
            "integrated {} vs naive {expect}", loud.integrated);
        assert!(loud.true_peak_db > -20.0 && loud.true_peak_db < 0.0);
    }

    /// Simulate Shawn's scenario: integrated -14.8, target -14,
    /// recent loudness lagging as a 10 s average of post-gain
    /// audio. Press auto loudness repeatedly (toggle cycles);
    /// gain must settle near +0.8 total, never climb per press.
    #[test]
    fn repeated_toggle_cycles_do_not_stack() {
        let target = -14.0f32;
        let pre_gain_recent = -14.8f32; // loudness at gain 0
        let mut gain = 0.0f32;
        let mut recent = pre_gain_recent;
        let mut ctl = LoudnessController::default();
        let mut now = 0.0f64;
        // 30 toggle cycles, 1 s apart, audio playing throughout:
        // recent chases (pre_gain + gain) with 10 s averaging lag.
        for cycle in 0..30 {
            let on = cycle % 2 == 0;
            for _ in 0..10 {
                now += 0.1;
                // 10 s window: recent moves 1% per 100 ms toward
                // the true post-gain loudness.
                recent += (pre_gain_recent + gain - recent) * 0.01;
                if on {
                    if let Some(g) = ctl.step(now, recent, recent, target, gain) {
                        gain = g;
                    }
                }
            }
        }
        // Settled near +0.8 (deadband allows a little under),
        // definitely not +0.8 per press.
        assert!(gain > 0.2 && gain < 1.4,
            "gain settled at {gain}, expected ~+0.8");
        assert!((pre_gain_recent + gain - target).abs() < 0.6);
    }

    #[test]
    fn engaging_at_target_changes_nothing() {
        let mut ctl = LoudnessController::default();
        // Already at -14: no step, ever, however often pressed.
        for i in 0..20 {
            assert_eq!(ctl.step(i as f64 * 3.0, -14.0, -13.0, -14.0, 2.8), None);
            assert_eq!(ctl.step(i as f64 * 3.0, -14.2, -13.0, -14.0, 2.8), None);
        }
    }

    #[test]
    fn frozen_measurement_never_stacks() {
        // Paused host: measurement frozen at -14.8 while gain was
        // already raised. Only the first bounded step may happen.
        let mut ctl = LoudnessController::default();
        let mut gain = 2.8f32;
        let mut steps = 0;
        for i in 0..50 {
            if let Some(g) = ctl.step(i as f64 * 3.0, -14.8, -14.0, -14.0, gain) {
                gain = g;
                steps += 1;
            }
        }
        assert_eq!(steps, 1);
        assert!(gain <= 2.8 + LoudnessController::MAX_STEP + 1e-4);
    }

    #[test]
    fn turns_down_when_too_loud() {
        let mut ctl = LoudnessController::default();
        let g = ctl.step(10.0, -8.0, -8.0, -14.0, 0.0).unwrap();
        assert!(g < 0.0);
    }

    #[test]
    fn learn_then_lock_settles_and_relearn_is_idempotent() {
        // Playthrough simulation: recent lags post-gain loudness.
        let run_cycle = |ctl: &mut LoudnessController, gain: &mut f32,
                         recent: &mut f32, now: &mut f64| -> f32 {
            ctl.begin_learning();
            let mut locked = None;
            for _ in 0..600 {
                *now += 0.1;
                *recent += (-14.8 + *gain - *recent) * 0.01;
                match ctl.tick(*now, *recent, *recent, -14.0, *gain, false, 0.0) {
                    LoudAction::SetGain(g) => *gain = g,
                    LoudAction::SetClip(_) => panic!("clip off in this test"),
                    LoudAction::Lock(g) => { locked = Some(g); break; }
                    LoudAction::None => {}
                }
            }
            locked.expect("must lock when settled")
        };
        let (mut ctl, mut gain, mut recent, mut now) =
            (LoudnessController::default(), 0.0f32, -14.8f32, 0.0f64);
        let first = run_cycle(&mut ctl, &mut gain, &mut recent, &mut now);
        assert!(!ctl.learning);
        assert_eq!(ctl.locked_gain, Some(first));
        assert!(first > 0.2 && first < 1.4, "locked {first}, expected ~+0.8");
        // Re-engage: re-learns, settles at (nearly) the same gain —
        // never stacks another +0.8.
        let second = run_cycle(&mut ctl, &mut gain, &mut recent, &mut now);
        assert!((second - first).abs() < 0.35,
            "relearn locked {second} vs first {first}");
        let third = run_cycle(&mut ctl, &mut gain, &mut recent, &mut now);
        assert!((third - first).abs() < 0.35);
    }

    #[test]
    fn own_gain_change_is_not_a_manual_touch() {
        // Controller sets gain at t=10; host lag means value()
        // reads the old gain for a while. Must NOT disengage.
        let mut ctl = LoudnessController::default();
        let g = ctl.step(10.0, -16.0, -15.0, -14.0, 0.0).unwrap();
        for i in 0..20 {
            let now = 10.0 + i as f64 * 0.1;
            assert!(!ctl.manual_touch(now, 0.0),
                "false manual touch at {now}");
        }
        // Host catches up: value matches what we set.
        for i in 0..20 {
            assert!(!ctl.manual_touch(13.0 + i as f64 * 0.1, g));
        }
        // Genuine sustained manual change after grace: detected.
        let mut detected = false;
        for i in 0..10 {
            if ctl.manual_touch(16.0 + i as f64 * 0.1, g + 3.0) {
                detected = true;
            }
        }
        assert!(detected);
    }
    #[test]
    fn soft_clip_to_target_steps_only_when_ceiling_limited() {
        let mut ctl = LoudnessController::default();
        ctl.begin_learning();
        // Below target, ceiling-limited, toggle on: clip step,
        // no gain step that tick.
        match ctl.tick(10.0, -16.0, -15.0, -14.0, 3.0, true, 1.0) {
            LoudAction::SetClip(d) => assert!((d - 1.2).abs() < 1e-4),
            other => panic!("expected SetClip, got {other:?}"),
        }
        // Toggle off (editor passes false): normal gain step.
        let mut ctl = LoudnessController::default();
        ctl.begin_learning();
        match ctl.tick(10.0, -16.0, -15.0, -14.0, 3.0, false, 1.0) {
            LoudAction::SetGain(_) => {}
            other => panic!("expected SetGain, got {other:?}"),
        }
        // At/above target: never raise clip (gain may turn down).
        let mut ctl = LoudnessController::default();
        ctl.begin_learning();
        assert!(!matches!(
            ctl.tick(10.0, -13.0, -13.0, -14.0, 3.0, true, 1.0),
            LoudAction::SetClip(_)));
        // Cap: drive at max falls back to gain steps.
        let mut ctl = LoudnessController::default();
        ctl.begin_learning();
        match ctl.tick(10.0, -16.0, -15.0, -14.0, 3.0, true,
                       LoudnessController::CLIP_MAX) {
            LoudAction::SetGain(_) => {}
            other => panic!("expected SetGain at cap, got {other:?}"),
        }
        // Frozen measurement: clip steps cannot stack either.
        let mut ctl = LoudnessController::default();
        ctl.begin_learning();
        let mut drive = 0.0f32;
        let mut steps = 0;
        for i in 0..20 {
            if let LoudAction::SetClip(d) = ctl.tick(
                10.0 + i as f64 * 3.0, -16.0, -15.0, -14.0, 3.0,
                true, drive) {
                drive = d;
                steps += 1;
            }
        }
        assert_eq!(steps, 1);
    }
}
