//! Diagnostics logging: a rotating log file the user can copy
//! and send when something misbehaves.
//!
//! Rules that shape this module:
//! - The audio thread never does file IO, never locks, and never
//!   allocates. It may only push fixed-size events into the
//!   lock-free ring below (atomic stores); the editor (UI
//!   thread) drains the ring and writes the file.
//! - Everything else (preset/reference/advisor/update events,
//!   errors) is logged from UI or worker threads into a pending
//!   queue, flushed to disk from the UI thread.
//! - No audio content is ever logged: event names, settings
//!   state, file names, and measurements only.
//! - On by default; the toggle lives in the Manual panel and
//!   persists in Documents/Mastering Reality, next to the user
//!   presets. The log rotates at about 1 MB (one backup kept).

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const MAX_LOG_BYTES: u64 = 1024 * 1024;
const LOG_FILE: &str = "mastering-reality.log";
const PREF_FILE: &str = "diagnostics-logging.txt";
const MAX_LINE_CHARS: usize = 600;
const MAX_PENDING: usize = 512;

/// Documents/Mastering Reality (same folder as user presets).
/// MASTERING_REALITY_LOG_DIR overrides it (tests, support).
pub fn log_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MASTERING_REALITY_LOG_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let docs = std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Documents"))
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join("Documents")))
        .unwrap_or_else(|_| PathBuf::from("."));
    docs.join("Mastering Reality")
}

pub fn log_path() -> PathBuf {
    log_dir().join(LOG_FILE)
}

/// Default ON: only an explicit saved "off" disables logging.
pub fn parse_pref(saved: Option<&str>) -> bool {
    !matches!(saved.map(str::trim), Some(t) if t.eq_ignore_ascii_case("off"))
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static INITIALIZED: OnceLock<()> = OnceLock::new();
static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LAST_FLUSH: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Read the saved toggle once per process and log startup.
/// Call from non-audio threads only (plugin initialize, editor
/// creation); the audio thread only ever reads ENABLED.
pub fn init(version: &str) {
    INITIALIZED.get_or_init(|| {
        let saved = std::fs::read_to_string(log_dir().join(PREF_FILE)).ok();
        ENABLED.store(parse_pref(saved.as_deref()), Ordering::Relaxed);
        let standalone =
            std::env::var("MASTERING_REALITY_STANDALONE").ok().as_deref() == Some("1");
        log_line(format!(
            "startup: Mastering Reality v{version} ({}/{}) {} logging {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            if standalone { "standalone" } else { "plugin (VST3/CLAP)" },
            if enabled() { "on" } else { "off" },
        ));
        flush_force();
    });
}

/// Toggle from the Manual panel. Persists next to the presets.
pub fn set_enabled(on: bool) {
    if on {
        ENABLED.store(true, Ordering::Relaxed);
        log_line("diagnostics logging enabled".into());
    } else {
        // Record the switch-off itself, then go quiet.
        log_line("diagnostics logging disabled".into());
        flush_force();
        ENABLED.store(false, Ordering::Relaxed);
    }
    let dir = log_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join(PREF_FILE), if on { "on" } else { "off" });
    }
    if on {
        flush_force();
    }
}

/// One line from a UI/worker thread. Never call from audio.
pub fn log_line(msg: String) {
    if !enabled() {
        return;
    }
    let line = format!("{} {}", timestamp_now(), sanitize(&msg));
    if let Ok(mut pending) = PENDING.lock() {
        if pending.len() >= MAX_PENDING {
            pending.remove(0);
        }
        pending.push(line);
    }
}

pub fn error(msg: String) {
    log_line(format!("ERROR: {msg}"));
}

/// Collapse to a single bounded line: log entries are events,
/// not documents (and never audio or answer text dumps).
pub fn sanitize(msg: &str) -> String {
    let mut out: String = msg
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .take(MAX_LINE_CHARS)
        .collect();
    if msg.chars().count() > MAX_LINE_CHARS {
        out.push_str("...");
    }
    out
}

fn timestamp_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_timestamp(secs)
}

/// UTC "YYYY-MM-DD HH:MM:SS" from Unix seconds (no date crate).
pub fn format_timestamp(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

// ---- Audio-thread ring buffer (lock-free, fixed size) ----
//
// Producers (audio thread, possibly several plugin instances)
// claim a slot with one atomic fetch_add and publish it with a
// release store. The UI thread drains in order. Overflow drops
// the oldest events and the drain reports how many were lost.
// No allocation, no locking, no IO on the producer side.

pub const AUDIO_BLOCK_SIZE: u64 = 1;
pub const AUDIO_RESET: u64 = 2;

const RING_CAP: usize = 256;
static RING_HEAD: AtomicU64 = AtomicU64::new(0);
static RING_TAIL: AtomicU64 = AtomicU64::new(0);
static RING_SEQ: [AtomicU64; RING_CAP] = [const { AtomicU64::new(0) }; RING_CAP];
static RING_CODE: [AtomicU64; RING_CAP] = [const { AtomicU64::new(0) }; RING_CAP];
static RING_A: [AtomicU64; RING_CAP] = [const { AtomicU64::new(0) }; RING_CAP];
static RING_B: [AtomicU64; RING_CAP] = [const { AtomicU64::new(0) }; RING_CAP];

/// Audio-thread safe: two atomic ops and three relaxed stores.
pub fn audio_event(code: u64, a: u64, b: u64) {
    if !enabled() {
        return;
    }
    let idx = RING_HEAD.fetch_add(1, Ordering::Relaxed);
    let slot = (idx as usize) % RING_CAP;
    RING_CODE[slot].store(code, Ordering::Relaxed);
    RING_A[slot].store(a, Ordering::Relaxed);
    RING_B[slot].store(b, Ordering::Relaxed);
    RING_SEQ[slot].store(idx + 1, Ordering::Release);
}

fn drain_audio_ring(out: &mut Vec<String>) {
    let head = RING_HEAD.load(Ordering::Acquire);
    let mut tail = RING_TAIL.load(Ordering::Relaxed);
    let mut dropped = 0u64;
    while tail < head {
        let slot = (tail as usize) % RING_CAP;
        let seq = RING_SEQ[slot].load(Ordering::Acquire);
        if seq == tail + 1 {
            let code = RING_CODE[slot].load(Ordering::Relaxed);
            let a = RING_A[slot].load(Ordering::Relaxed);
            let b = RING_B[slot].load(Ordering::Relaxed);
            // A producer may have overwritten this slot between
            // the seq check and the reads; only trust the values
            // if the sequence still matches.
            if RING_SEQ[slot].load(Ordering::Acquire) == tail + 1 {
                out.push(format!(
                    "{} {}",
                    timestamp_now(),
                    match code {
                        AUDIO_BLOCK_SIZE => format!(
                            "host block size: {a} samples at {} Hz",
                            f32::from_bits(b as u32)
                        ),
                        AUDIO_RESET => "host reset".to_string(),
                        _ => format!("audio event {code} ({a}, {b})"),
                    }
                ));
            } else {
                dropped += 1;
            }
            tail += 1;
        } else if seq > tail + 1 {
            // Overwritten before draining: skip the lost range.
            let lost = seq - 1 - tail;
            dropped += lost;
            tail += lost;
        } else {
            // Producer claimed the slot but has not published
            // yet; leave it for the next flush.
            break;
        }
    }
    RING_TAIL.store(tail, Ordering::Relaxed);
    if dropped > 0 {
        out.push(format!(
            "{} diagnostics ring overflow: {dropped} audio event(s) dropped",
            timestamp_now()
        ));
    }
}

// ---- Flushing (UI thread) ----

/// Called every editor frame; writes at most every 250 ms and
/// only when something is queued.
pub fn flush() {
    let due = LAST_FLUSH
        .lock()
        .map(|last| {
            last.map(|t| t.elapsed() >= std::time::Duration::from_millis(250))
                .unwrap_or(true)
        })
        .unwrap_or(false);
    if due {
        flush_force();
    }
}

/// Drain the ring + pending queue and append to the log file,
/// rotating first if the batch would pass the size cap.
/// UI/worker threads only; failures are silent (logging must
/// never break the plugin, and there is nowhere to log them).
pub fn flush_force() {
    if let Ok(mut last) = LAST_FLUSH.lock() {
        *last = Some(std::time::Instant::now());
    }
    let mut lines: Vec<String> = Vec::new();
    drain_audio_ring(&mut lines);
    if let Ok(mut pending) = PENDING.lock() {
        lines.append(&mut pending);
    }
    if lines.is_empty() {
        return;
    }
    let mut batch = lines.join("\n");
    batch.push('\n');
    let _ = append_rotating(&log_path(), &batch, MAX_LOG_BYTES);
}

/// Append `batch`, rotating `path` to `path.1` first when the
/// current file plus the batch would exceed `max_bytes`.
/// Keeps one backup, so disk use stays near 2x the cap.
pub fn append_rotating(path: &std::path::Path, batch: &str, max_bytes: u64)
    -> std::io::Result<()>
{
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let current = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if current > 0 && current + batch.len() as u64 > max_bytes {
        let backup = path.with_extension("log.1");
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::rename(path, &backup);
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(batch.as_bytes())
}

/// Current log contents for the Copy log button (flushes first).
/// The current file is capped near 1 MB by rotation, so this is
/// bounded; the rotated backup is left on disk.
pub fn copy_text() -> String {
    flush_force();
    std::fs::read_to_string(log_path()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logging_defaults_on_only_explicit_off_disables() {
        assert!(parse_pref(None));
        assert!(parse_pref(Some("on")));
        assert!(parse_pref(Some("")));
        assert!(parse_pref(Some("garbage")));
        assert!(!parse_pref(Some("off")));
        assert!(!parse_pref(Some(" OFF\n")));
    }

    #[test]
    fn timestamps_are_utc_civil_dates() {
        assert_eq!(format_timestamp(0), "1970-01-01 00:00:00 UTC");
        // 2026-12-19 11:46:55 EST = 16:46:55 UTC.
        assert_eq!(format_timestamp(1_797_698_815), "2026-12-19 16:46:55 UTC");
        assert_eq!(format_timestamp(951_782_400), "2000-02-29 00:00:00 UTC");
    }

    #[test]
    fn sanitize_is_single_bounded_line() {
        assert_eq!(sanitize("a\nb\rc"), "a b c");
        let long = "x".repeat(MAX_LINE_CHARS + 50);
        let out = sanitize(&long);
        assert_eq!(out.chars().count(), MAX_LINE_CHARS + 3);
        assert!(out.ends_with("..."));
    }

    #[test]
    fn rotating_append_caps_and_keeps_one_backup() {
        let dir = std::env::temp_dir()
            .join(format!("mr-diag-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mastering-reality.log");
        append_rotating(&path, "first\n", 20).unwrap();
        append_rotating(&path, "second line here\n", 20).unwrap();
        // 6 + 17 > 20: rotated before the second append.
        assert_eq!(std::fs::read_to_string(&path).unwrap(),
                   "second line here\n");
        assert_eq!(std::fs::read_to_string(dir.join("mastering-reality.log.1"))
                   .unwrap(), "first\n");
        // Third append rotates again; only one backup survives.
        append_rotating(&path, "third line here!!\n", 20).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(),
                   "third line here!!\n");
        assert_eq!(std::fs::read_to_string(dir.join("mastering-reality.log.1"))
                   .unwrap(), "second line here\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn audio_ring_drains_in_order_and_reports_overflow() {
        // Drain whatever earlier tests/process state left, then
        // push a known sequence. Tests in this module share the
        // global ring, so keep this to relative assertions.
        let mut sink = Vec::new();
        drain_audio_ring(&mut sink);
        audio_event(AUDIO_BLOCK_SIZE, 512, 48000f32.to_bits() as u64);
        audio_event(AUDIO_RESET, 0, 0);
        let mut out = Vec::new();
        drain_audio_ring(&mut out);
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(out[0].contains("host block size: 512 samples at 48000 Hz"),
                "{}", out[0]);
        assert!(out[1].contains("host reset"), "{}", out[1]);
        // Overflow: push more than capacity without draining;
        // the drain keeps the newest events and reports drops.
        for i in 0..(RING_CAP as u64 + 10) {
            audio_event(AUDIO_BLOCK_SIZE, i, 44100f32.to_bits() as u64);
        }
        let mut out = Vec::new();
        drain_audio_ring(&mut out);
        assert!(out.iter().any(|l| l.contains("dropped")), "{out:?}");
        assert!(out.iter().any(|l| l.contains(
            &format!("host block size: {} samples", RING_CAP + 9))), "{out:?}");
    }
}
