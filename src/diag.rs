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
//!   persists next to the user presets: Documents/Mastering
//!   Reality on Windows, ~/Library/Application Support/
//!   Mastering Reality on macOS (Documents is TCC-protected
//!   there and is never touched). The log rotates at about
//!   1 MB (one backup kept).
//! - A panic (standalone or plugin) also writes a timestamped
//!   crash report to the real Downloads folder, best-effort,
//!   never overwriting an earlier one, and chains to whatever
//!   panic hook was installed before ours so the host's own
//!   handling is preserved.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const MAX_LOG_BYTES: u64 = 1024 * 1024;
/// Short commit this binary was built from (build.rs).
pub const BUILD: &str = env!("MR_BUILD");
const LOG_FILE: &str = "mastering-reality.log";
const PREF_FILE: &str = "diagnostics-logging.txt";
const MAX_LINE_CHARS: usize = 600;
const MAX_PENDING: usize = 512;

/// No console window for any child process, ever: this is a GUI
/// app (and a VST3 inside a DAW), so a console child spawned
/// without CREATE_NO_WINDOW gets a brand-new visible console.
/// The only Windows children left are the named update helper
/// and the installer; registry reads, browser opens, and the
/// OS version go through Win32 APIs directly (no reg.exe, no
/// cmd, no the old script host, no the rundll host — all Defender heuristics).
/// No-op elsewhere.
pub(crate) fn hide_console(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Sanitize spawn args for the log: URLs keep only
/// scheme/host/path (a prefilled-issue URL carries the log
/// itself in its query), everything else is redacted like a
/// Send log tail. Pure apart from redaction env lookups.
pub fn sanitize_spawn_args(args: &[String]) -> String {
    let cleaned: Vec<String> = args.iter().map(|arg| {
        let arg = if arg.starts_with("http://")
            || arg.starts_with("https://")
        {
            arg.split(['?', '#']).next().unwrap_or(arg).to_string()
        } else {
            arg.clone()
        };
        redact_for_issue(&arg)
    }).collect();
    sanitize(&cleaned.join(" "))
}

/// One line per console-capable spawn, so a stray console
/// window can be pinned to its origin: app, child pid, exe
/// basename, sanitized args, creation flags, and the parent
/// context (this process: pid, exe, standalone/plugin).
/// log_line adds the timestamp. Call right after spawning
/// (pid known) or on spawn failure (pid None).
pub fn log_spawn(context: &str, exe: &str, args: &[String],
                 flags: &str, pid: Option<u32>) {
    let exe = std::path::Path::new(exe).file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| exe.to_string());
    log_line(format!(
        "spawn: app=Mastering Reality context={context} exe={exe} \
         pid={} flags={flags} parent_pid={} parent_exe={} \
         parent_format={} args=[{}]",
        pid.map(|p| p.to_string()).unwrap_or_else(|| "unknown".into()),
        std::process::id(), host_exe_name(), format_label(),
        sanitize_spawn_args(args)));
}

/// Creation-flags label for a spawn on this platform.
pub fn spawn_flags() -> &'static str {
    if cfg!(windows) { "CREATE_NO_WINDOW" } else { "n/a" }
}


/// Defender-relevant classification of a Windows error code:
/// a quarantined/blocked file or a declined UAC prompt must
/// be distinguishable in the log from an ordinary failure.
pub fn classify_os_error(code: i32) -> &'static str {
    match code {
        2 | 3 => "not-found (quarantine-suspected if the file was installed)",
        5 => "access-denied (Defender/SmartScreen block suspected)",
        32 | 33 => "sharing-violation (file locked)",
        225 => "virus-infected/blocked by antivirus",
        226 => "virus-deleted (quarantined by antivirus)",
        1223 => "uac-cancelled (elevation declined)",
        _ => "other",
    }
}

/// ShellExecuteW (open verb) — the browser/default-handler
/// open without the rundll host or cmd. Ok when the shell accepted
/// it (return value > 32); Err names the outcome.
#[cfg(windows)]
pub fn shell_execute_open(file: &str) -> Result<(), String> {
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            verb: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let verb = wide("open");
    let file_w = wide(file);
    let rc = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(),
                      file_w.as_ptr(), std::ptr::null(),
                      std::ptr::null(), 1) // SW_SHOWNORMAL
    };
    if rc > 32 {
        Ok(())
    } else {
        Err(format!(
            "ShellExecute failed ({rc}: {})",
            classify_os_error(rc as i32)))
    }
}

/// Start `file` elevated (runas verb, SW_HIDE) without
/// waiting — the pending-VST3 waiter. A declined UAC prompt
/// is logged as its own outcome, never a silent failure.
#[cfg(windows)]
pub fn shell_execute_runas(file: &str, params: &str)
    -> Result<(), String>
{
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            verb: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let verb = wide("runas");
    let file_w = wide(file);
    let params_w = wide(params);
    let rc = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(),
                      file_w.as_ptr(), params_w.as_ptr(),
                      std::ptr::null(), 0) // SW_HIDE
    };
    if rc > 32 {
        log_line("elevation outcome: runas accepted".into());
        Ok(())
    } else {
        let code = unsafe { GetLastError() } as i32;
        let code = if code == 0 { rc as i32 } else { code };
        log_line(format!(
            "elevation outcome: runas refused win32_error={code} [{}]",
            classify_os_error(code)));
        Err(format!(
            "elevation refused (Windows error {code}: {})",
            classify_os_error(code)))
    }
}
#[cfg(not(windows))]
pub fn shell_execute_runas(_file: &str, _params: &str)
    -> Result<(), String>
{
    Err("elevation is Windows-only".into())
}

/// Pure app-dir decision: macOS is ~/Library/Application
/// Support/Mastering Reality and Documents is never even
/// constructed; other platforms keep Documents/Mastering
/// Reality exactly as before.
pub fn app_dir_for(is_macos: bool,
                   home: Option<&std::path::Path>,
                   userprofile: Option<&std::path::Path>)
    -> PathBuf {
    if is_macos {
        return home.map(|h| h.join("Library")
                .join("Application Support")
                .join("Mastering Reality"))
            .unwrap_or_else(|| PathBuf::from("Library")
                .join("Application Support")
                .join("Mastering Reality"));
    }
    let docs = userprofile.map(|p| p.join("Documents"))
        .or_else(|| home.map(|h| h.join("Documents")))
        .unwrap_or_else(|| PathBuf::from("."));
    docs.join("Mastering Reality")
}

pub fn app_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from)
        .filter(|h| !h.as_os_str().is_empty());
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|h| !h.as_os_str().is_empty());
    app_dir_for(cfg!(target_os = "macos"),
        home.as_deref(), profile.as_deref())
}

/// Source label for the chosen app dir (pure).
pub fn app_dir_source(path: &std::path::Path) -> &'static str {
    if path.components().any(|c| c.as_os_str() == "Documents") {
        "documents"
    } else if path.components().any(|c|
        c.as_os_str() == "Application Support") {
        "application_support"
    } else {
        "other"
    }
}

/// Log dir = app dir (same folder as user presets).
/// MASTERING_REALITY_LOG_DIR overrides it (tests, support).
pub fn log_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MASTERING_REALITY_LOG_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    app_dir()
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
        install_panic_hook(version);
        mark_session_start();
        log_line(format!(
            "startup: Mastering Reality v{version} build {BUILD} ({}/{}) os_version={} gpu=not-exposed-by-egui-baseview {} host {} pid={} elevated={} logging {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            os_version(),
            format_label(),
            host_exe_name(),
            std::process::id(),
            is_elevated().map(|b| b.to_string())
                .unwrap_or_else(|| "unknown".into()),
            if enabled() { "on" } else { "off" },
        ));
        log_line(format!(
            "paths: source={} app_dir={} purpose=log/presets/prefs{}",
            app_dir_source(&app_dir()),
            app_dir().display(),
            if cfg!(target_os = "macos") {
                " legacy=~/Documents/Mastering Reality purpose=pre-move log/presets decision=never statted/read/written/scanned"
            } else { "" }));
        startup_state_line();
        flush_force();
    });
}

/// Second startup line: update/persistence state and
/// Defender-relevant presence checks, so a quarantined exe,
/// helper, or shortcut is visible in the log instead of
/// failing silently later. Standalone only for the file
/// checks (the VST3's host exe is the DAW, not ours); this
/// app registers no autostart (no Run key, no Startup
/// shortcut) and the line says so every launch.
fn startup_state_line() {
    let state = std::env::var("LOCALAPPDATA")
        .map(|d| PathBuf::from(d).join("MasteringReality"))
        .unwrap_or_else(|_| {
            std::env::var("HOME").map(|h| PathBuf::from(h)
                .join("Library/Application Support/MasteringReality"))
                .unwrap_or_else(|_| PathBuf::from("."))
        });
    let read = |name: &str| {
        std::fs::read_to_string(state.join(name)).ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    let installed = read("installed-fingerprint.txt")
        .map(|fp| short_fingerprint(&fp))
        .unwrap_or_else(|| "none-recorded".into());
    let pending = read("pending-fingerprint.txt")
        .map(|fp| short_fingerprint(&fp))
        .unwrap_or_else(|| "none".into());
    let staged = read("staged-update.txt")
        .map(|t| short_fingerprint(
            t.lines().next().unwrap_or("")))
        .unwrap_or_else(|| "none".into());
    let mut checks = String::new();
    if format_label() == "standalone" {
        let exe = std::env::current_exe().unwrap_or_default();
        let helper = exe.parent()
            .map(|d| d.join("MasteringRealityUpdateHelper.exe"))
            .unwrap_or_default();
        checks = format!(
            " exe_present={} helper_present={}",
            exe.is_file(), helper.is_file());
        #[cfg(windows)]
        {
            let start_menu = std::env::var("APPDATA")
                .map(|d| PathBuf::from(d).join(
                    r"Microsoft\Windows\Start Menu\Programs\Mastering Reality\Mastering Reality.lnk"))
                .unwrap_or_default();
            let desktop = std::env::var("USERPROFILE")
                .map(|d| PathBuf::from(d)
                    .join(r"Desktop\Mastering Reality.lnk"))
                .unwrap_or_default();
            checks += &format!(
                " start_menu_shortcut={} desktop_shortcut={}",
                start_menu.is_file(), desktop.is_file());
            if !helper.is_file() {
                log_line("defender-relevant: update helper exe                           missing beside the standalone                           (quarantine-suspected if it was                           installed); automatic install will                           use the cached copy or Manual".into());
                let _ = export_to_downloads(
                    env!("CARGO_PKG_VERSION"),
                    "update helper exe missing (quarantine-suspected)");
            }
        }
    }
    log_line(format!(
        "startup state: installed_fp={installed}          pending_fp={pending} staged_fp={staged}          autostart=none (no Run key, no Startup shortcut)          persistence=pending-vst3-record-only{checks}"));
}

/// Is this process running elevated? None when the probe is
/// unavailable — the startup line says "unknown", never a guess.
pub fn is_elevated() -> Option<bool> {
    #[cfg(windows)]
    unsafe {
        #[link(name = "shell32")]
        extern "system" { fn IsUserAnAdmin() -> i32; }
        return Some(IsUserAnAdmin() != 0);
    }
    #[cfg(unix)]
    unsafe {
        extern "C" { fn getuid() -> u32; }
        return Some(getuid() == 0);
    }
    #[allow(unreachable_code)]
    None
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

/// Repeat throttle: the identical message inside 60s is
/// counted, not re-queued; the count flushes ahead of the
/// next different line. Pure decision, unit-tested.
#[derive(Default)]
struct RepeatThrottle {
    last: String,
    suppressed: u64,
}
impl RepeatThrottle {
    fn decide(&mut self, msg: &str, within_window: bool)
        -> (bool, u64) {
        if within_window && msg == self.last {
            self.suppressed += 1;
            return (false, 0);
        }
        let flush = self.suppressed;
        self.suppressed = 0;
        self.last = msg.to_string();
        (true, flush)
    }
}

fn queue_line(msg: &str) {
    let line = format!("{} {}", timestamp_now(), sanitize(msg));
    if let Ok(mut pending) = PENDING.lock() {
        if pending.len() >= MAX_PENDING {
            pending.remove(0);
        }
        pending.push(line);
    }
}

/// One line from a UI/worker thread. Never call from audio.
pub fn log_line(msg: String) {
    if !enabled() {
        return;
    }
    static THROTTLE: Mutex<Option<(RepeatThrottle, std::time::Instant)>> =
        Mutex::new(None);
    let (write, flush) = {
        let mut g = THROTTLE.lock()
            .unwrap_or_else(|e| e.into_inner());
        let (state, at) = g.get_or_insert_with(
            || (RepeatThrottle::default(), std::time::Instant::now()));
        let within = at.elapsed() < std::time::Duration::from_secs(60);
        let out = state.decide(&msg, within);
        if out.0 { *at = std::time::Instant::now(); }
        out
    };
    if flush > 0 {
        queue_line(&format!(
            "diagnostics repeat throttle: {flush} identical \
             line(s) suppressed in the last minute"));
    }
    if write { queue_line(&msg); }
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
/// 30 s audio summaries (counters, never per-block): a =
/// affected frames, b = frames in the window.
pub const AUDIO_SUMMARY_CEILING: u64 = 3;
pub const AUDIO_SUMMARY_CLIP: u64 = 4;
/// a = input frames over 0 dBFS, b = non-finite input frames.
pub const AUDIO_SUMMARY_INPUT: u64 = 5;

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

fn pct(a: u64, b: u64) -> f64 {
    if b == 0 { 0.0 } else { a as f64 * 100.0 / b as f64 }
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
                        AUDIO_SUMMARY_CEILING => format!(
                            "audio summary: ceiling-limited {a} of {b} frames ({:.1}%) in last window",
                            pct(a, b)),
                        AUDIO_SUMMARY_CLIP => format!(
                            "audio summary: soft clip reduced peak >0.1 dB on {a} of {b} frames ({:.1}%) in last window",
                            pct(a, b)),
                        AUDIO_SUMMARY_INPUT => format!(
                            "audio summary: input over 0 dBFS on {a} frame(s), non-finite input on {b} frame(s) in last window"),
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
    heartbeat_if_due();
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
pub fn flush_force() { flush_inner(true); }

/// Hourly heartbeat, standalone only (the VST3 inside a DAW
/// must not write on a timer): a long quiet session still
/// proves the editor loop is alive and names its uptime, so
/// a silent stretch is distinguishable from a wedged process.
fn heartbeat_if_due() {
    if format_label() != "standalone" { return; }
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let due = {
        let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
        match *g {
            None => { *g = Some(std::time::Instant::now()); false }
            Some(at) if at.elapsed()
                >= std::time::Duration::from_secs(3600) => {
                *g = Some(std::time::Instant::now());
                true
            }
            Some(_) => false,
        }
    };
    if due {
        log_line(format!(
            "heartbeat uptime_s={} format=standalone pid={}",
            session_elapsed_secs(), std::process::id()));
    }
}

/// Rotate `path` to `path.1` (deleting any old backup first)
/// when it has reached `max_bytes`. For the helper logs
/// (update-helper.log, pending-vst3.log) that helpers
/// append to; the standalone calls this before a
/// helper starts so they stay bounded like the main log.
pub fn rotate_file_if_large(path: &std::path::Path, max_bytes: u64) {
    if std::fs::metadata(path)
        .map(|m| m.len() >= max_bytes).unwrap_or(false) {
        let backup = path.with_extension("log.1");
        let _ = std::fs::remove_file(&backup);
        let _ = std::fs::rename(path, &backup);
    }
}

/// Crash-path flush: try_lock only, so a panic that happened
/// while a logging lock was held cannot deadlock the hook.
fn flush_crash() { flush_inner(false); }

fn flush_inner(blocking: bool) {
    if blocking {
        if let Ok(mut last) = LAST_FLUSH.lock() {
            *last = Some(std::time::Instant::now());
        }
    } else if let Ok(mut last) = LAST_FLUSH.try_lock() {
        *last = Some(std::time::Instant::now());
    }
    let mut lines: Vec<String> = Vec::new();
    drain_audio_ring(&mut lines);
    if blocking {
        if let Ok(mut pending) = PENDING.lock() {
            lines.append(&mut pending);
        }
    } else if let Ok(mut pending) = PENDING.try_lock() {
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

/// Whole current log file (flushes first). Internal: the
/// Copy log button and Send log each truncate/redact from
/// this; the rotated backup is left on disk.
fn raw_log_text() -> String {
    flush_force();
    std::fs::read_to_string(log_path()).unwrap_or_default()
}

/// Clipboard budget for Copy log: paste targets truncate long
/// pastes from the end, and the newest lines are at the tail,
/// so copying the whole ~1 MB log lost exactly the lines that
/// matter. Copy only the newest ~24k chars instead.
pub const COPY_LOG_MAX_CHARS: usize = 24_000;

pub struct CopyLog {
    pub text: String,
    /// Log lines included (header not counted).
    pub lines: usize,
    pub total_lines: usize,
}

/// Build the Copy log payload from `log_text`: sanitized the
/// same way as Send log (paths/usernames, hosts, emails, IPs,
/// token-shaped strings redacted), then the newest whole lines
/// that fit COPY_LOG_MAX_CHARS including the header. Pure
/// apart from the redaction env lookups.
pub fn copy_payload(log_text: &str, timestamp: &str) -> CopyLog {
    let health = health_line("MasteringReality",
        env!("CARGO_PKG_VERSION"));
    let redacted = redact_for_issue(log_text);
    let all: Vec<&str> = redacted.lines().collect();
    let total = all.len();
    if total == 0 {
        return CopyLog {
            text: format!(
                "{health}\n\
                 Mastering Reality diagnostics (copied {timestamp}, \
                 newest 0 of 0 lines)\n\
                 (log was empty — diagnostics logging may be off)\n"),
            lines: 0,
            total_lines: 0,
        };
    }
    // Header length depends on the counts; iterate to a fixed
    // point (counts only shrink as the header grows).
    let mut keep = total;
    loop {
        let header = format!(
            "{health}\n\
             Mastering Reality diagnostics (copied {timestamp}, \
             newest {keep} of {total} lines)\n");
        let budget = COPY_LOG_MAX_CHARS
            .saturating_sub(header.chars().count());
        let mut used = 0usize;
        let mut fit = 0usize;
        for line in all.iter().rev() {
            let cost = line.chars().count() + 1; // + newline
            if used + cost > budget {
                break;
            }
            used += cost;
            fit += 1;
        }
        if fit == keep {
            let mut text = header;
            for line in &all[total - keep..] {
                text.push_str(line);
                text.push('\n');
            }
            return CopyLog { text, lines: keep, total_lines: total };
        }
        keep = fit;
        if keep == 0 {
            // Newest line alone exceeds the budget (log lines
            // are capped near 600 chars, so this is only a
            // guard): keep its tail so the paste still ends
            // with the newest content.
            let header = format!(
                "{health}\n\
                 Mastering Reality diagnostics (copied {timestamp}, \
                 newest 1 of {total} lines)\n");
            let budget = COPY_LOG_MAX_CHARS
                .saturating_sub(header.chars().count() + 1);
            let tail: String = all[total - 1].chars()
                .skip(all[total - 1].chars().count().saturating_sub(budget))
                .collect();
            return CopyLog {
                text: format!("{header}{tail}\n"),
                lines: 1,
                total_lines: total,
            };
        }
    }
}

// ---- Health summary / update preflight / stall watchdog ----

static UPDATE_STATUS: Mutex<String> = Mutex::new(String::new());
static LAST_CLOCK_SKEW_SECS: Mutex<Option<i64>> = Mutex::new(None);
static OS_VERSION_CACHE: OnceLock<String> = OnceLock::new();

/// Latest updater status for the health line. The editor
/// mirrors its status text here; updater paths set it too, so
/// a copied/shared log says where the updater stood.
pub fn set_update_status(status: &str) {
    if let Ok(mut g) = UPDATE_STATUS.lock() {
        if *g != status {
            *g = status.to_string();
        }
    }
}

pub fn update_status() -> String {
    UPDATE_STATUS.lock().map(|g| g.clone()).unwrap_or_default()
}

/// One-line health summary: first line of every copied or
/// shared log (Copy log, Send log, Downloads export, crash
/// report), so a paste that loses its tail still identifies
/// the app, build, OS, uptime, and updater state.
pub fn health_line(app: &str, version: &str) -> String {
    mark_session_start();
    health_line_with(app, version, BUILD, &os_version(),
        session_elapsed_secs(), &update_status())
}

/// Pure form of [health_line] for tests.
pub fn health_line_with(app: &str, version: &str, build: &str,
                        os: &str, uptime_secs: u64,
                        update: &str) -> String {
    let app: String = app.chars().filter(|c| !c.is_whitespace()).collect();
    let update = sanitize(if update.trim().is_empty() {
        "not checked"
    } else {
        update.trim()
    });
    let update: String = update.chars().take(140).collect();
    format!(
        "health: app={app} version=v{version} build={build} \
         os={} ({}/{}) uptime={uptime_secs}s update={update}",
        sanitize(os), std::env::consts::OS, std::env::consts::ARCH)
}

/// Epoch seconds for an HTTP Date header
/// ("Wed, 30 Dec 2026 16:49:15 GMT"). Pure.
pub fn parse_http_date_epoch(text: &str) -> Option<i64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    // [weekday, day, month, year, hh:mm:ss, GMT]
    if parts.len() < 5 {
        return None;
    }
    let day: i64 = parts[1].parse().ok()?;
    let month: i64 = match parts[2] {
        "Jan" => 1, "Feb" => 2, "Mar" => 3, "Apr" => 4,
        "May" => 5, "Jun" => 6, "Jul" => 7, "Aug" => 8,
        "Sep" => 9, "Oct" => 10, "Nov" => 11, "Dec" => 12,
        _ => return None,
    };
    let year: i64 = parts[3].parse().ok()?;
    let mut hms = parts[4].split(':');
    let (h, m, s): (i64, i64, i64) = (
        hms.next()?.parse().ok()?,
        hms.next()?.parse().ok()?,
        hms.next()?.parse().ok()?);
    // Days from civil (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + m * 60 + s)
}

/// Record clock skew (local minus GitHub) from a response
/// Date header; returns the skew in seconds. Logging only:
/// a skewed clock never blocks an update.
pub fn record_clock_skew(date_header: Option<&str>) -> Option<i64> {
    let server = parse_http_date_epoch(date_header?)?;
    let local = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64).unwrap_or(0);
    let skew = local - server;
    if let Ok(mut g) = LAST_CLOCK_SKEW_SECS.lock() {
        *g = Some(skew);
    }
    Some(skew)
}

pub fn last_clock_skew_secs() -> Option<i64> {
    LAST_CLOCK_SKEW_SECS.lock().ok().and_then(|g| *g)
}

/// Bytes an update wants free before it starts: the download
/// plus the installed copy, with headroom. Pure.
pub fn update_needed_bytes(asset_size: u64) -> u64 {
    asset_size.saturating_mul(2)
        .max(asset_size.saturating_add(64 * 1024 * 1024))
}

/// Preflight log line (pure): free disk on the update volume
/// and clock skew vs GitHub, warning on either problem.
/// Warnings only — nothing here blocks the update.
pub fn update_preflight_line(free: Option<u64>, needed: u64,
                             skew_secs: Option<i64>) -> String {
    let disk = match free {
        Some(f) if f >= needed => format!(
            "free_disk_bytes={f} needed_bytes={needed} disk=ok"),
        Some(f) => format!(
            "free_disk_bytes={f} needed_bytes={needed} \
             WARNING: insufficient free disk space for update"),
        None => format!(
            "free_disk_bytes=unknown needed_bytes={needed} \
             disk=unknown"),
    };
    let clock = match skew_secs {
        Some(s) if s.abs() > 300 => format!(
            "clock_skew_s={s:+} WARNING: clock skew vs GitHub \
             exceeds 5min (logging only, update continues)"),
        Some(s) => format!("clock_skew_s={s:+} clock=ok"),
        None => "clock_skew_s=unknown clock=unknown".to_string(),
    };
    format!("update preflight: {disk} {clock}")
}

/// Log free disk + clock skew before an update download or
/// a staged install. `date_header` is the GitHub response
/// Date when one is in hand; otherwise the last skew seen
/// on an update check is reused.
pub fn log_update_preflight(dir: &std::path::Path, asset_size: u64,
                            date_header: Option<&str>) {
    let _ = std::fs::create_dir_all(dir);
    let free = fs2::available_space(dir).ok();
    let skew = record_clock_skew(date_header)
        .or_else(last_clock_skew_secs);
    log_line(update_preflight_line(
        free, update_needed_bytes(asset_size), skew));
}

/// UI freeze watchdog: a frame gap over 2s logs once;
/// further stalls inside 60s are counted, not repeated, and
/// the count rides the next logged stall. Pure decision —
/// the caller owns the frame clock and the logging.
#[derive(Clone, Default)]
pub struct FrameStallWatchdog {
    last_logged_at: Option<f64>,
    suppressed: u64,
}

impl FrameStallWatchdog {
    pub fn observe(&mut self, gap_secs: f64, now: f64)
        -> Option<String>
    {
        if gap_secs <= 2.0 {
            return None;
        }
        if let Some(at) = self.last_logged_at {
            if now - at < 60.0 {
                self.suppressed += 1;
                return None;
            }
        }
        self.last_logged_at = Some(now);
        let suppressed = std::mem::take(&mut self.suppressed);
        Some(if suppressed > 0 {
            format!(
                "WARNING: ui stall: frame gap {gap_secs:.1}s \
                 (>{}s; {suppressed} more stall(s) in the last \
                 minute suppressed; sleep/wake or a frozen UI)",
                2)
        } else {
            format!(
                "WARNING: ui stall: frame gap {gap_secs:.1}s \
                 (>2s; sleep/wake or a frozen UI)")
        })
    }
}

/// Copy log button payload (flushes first).
pub fn copy_log() -> CopyLog {
    copy_payload(&raw_log_text(), &timestamp_now())
}

/// Timestamped diagnostic export in the user's Downloads
/// known folder (redirected Downloads honored, never
/// hardcoded), for uploading when something misbehaves —
/// treated like the crash logs: sanitized (paths/usernames,
/// hosts, emails, IPs, tokens redacted), bounded (newest
/// ~256 KiB of log), never overwriting, pruned to the
/// newest 10 exports. Written on demand (Export log button)
/// and automatically on update failure, a missing/
/// quarantine-suspected exe or helper, and other
/// Defender-relevant events; panics already write their
/// crash report there. Returns the file name.
pub fn export_to_downloads(version: &str, reason: &str)
    -> Result<String, String>
{
    flush_force();
    let dir = downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!(
        "could not create the Downloads folder: {e}"))?;
    let tail = recent_log_tail(2000);
    let tail = if tail.len() > 256 * 1024 {
        tail[tail.len() - 256 * 1024..].to_string()
    } else {
        tail
    };
    let text = format!(
        "{}\n\
         Mastering Reality diagnostics export\n\
         time: {}\n\
         reason: {}\n\
         version: v{version} build {BUILD} ({}/{})\n\
         format: {}\n\
         host: {}\n\
         diagnostics logging: {}\n\n\
         recent log (newest lines, sanitized):\n{}\n",
        health_line("MasteringReality", version),
        timestamp_now(),
        sanitize(reason),
        std::env::consts::OS, std::env::consts::ARCH,
        format_label(), host_exe_name(),
        if enabled() { "on" } else { "off" },
        redact_for_issue(&tail));
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64).unwrap_or(0);
    let ts = format_timestamp(secs);
    let stamp: String = ts.chars()
        .filter(|c| c.is_ascii_digit()).take(14).collect();
    let (date, time) = stamp.split_at(8.min(stamp.len()));
    let mut written = None;
    for attempt in 0..100u32 {
        let name = if attempt == 0 {
            format!("MasteringReality-diagnostics-{date}-{time}.log")
        } else {
            format!("MasteringReality-diagnostics-{date}-{time}-{}-{attempt}.log",
                    std::process::id())
        };
        match std::fs::OpenOptions::new().write(true)
            .create_new(true).open(dir.join(&name))
        {
            Ok(mut f) => {
                f.write_all(text.as_bytes())
                    .map_err(|e| e.to_string())?;
                written = Some(name);
                break;
            }
            Err(e) if e.kind()
                == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!(
                "could not write the diagnostics export: {e}")),
        }
    }
    let name = written.ok_or(
        "diagnostics export name collision")?;
    prune_downloads_exports(&dir, 10);
    log_line(format!(
        "diagnostics export written to Downloads/{name} \
         reason={}", sanitize(reason)));
    flush_force();
    Ok(name)
}

/// Keep only the newest `keep` diagnostic exports in
/// Downloads (by modified time), like the crash-log prune.
fn prune_downloads_exports(dir: &std::path::Path, keep: usize) {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> =
        std::fs::read_dir(dir).map(|rd| {
            rd.flatten()
                .filter(|e| {
                    let n = e.file_name().to_string_lossy()
                        .into_owned();
                    n.starts_with("MasteringReality-diagnostics-")
                        && n.ends_with(".log")
                })
                .filter_map(|e| {
                    e.metadata().and_then(|m| m.modified()).ok()
                        .map(|t| (t, e.path()))
                })
                .collect()
        }).unwrap_or_default();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(path);
    }
}

// ---- Crash reports (Downloads) ----

static CRASH_HOOK: OnceLock<()> = OnceLock::new();
static CRASH_WRITING: AtomicBool = AtomicBool::new(false);

/// "standalone" or "plugin (VST3/CLAP)": nih-plug does not tell
/// the shared code which wrapper the host loaded, so the
/// format is stated as the pair rather than guessed.
pub fn format_label() -> &'static str {
    if std::env::var("MASTERING_REALITY_STANDALONE").ok().as_deref() == Some("1") {
        "standalone"
    } else {
        "plugin (VST3/CLAP)"
    }
}

/// Host executable file name only (never a full path).
pub fn host_exe_name() -> String {
    std::env::current_exe().ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "unknown".into())
}

/// Real Downloads folder (Known Folder on Windows, so a
/// redirected D:\\Downloads is honored; ~/Downloads on Mac).
/// MASTERING_REALITY_DOWNLOADS_DIR overrides (tests, support).
pub fn downloads_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MASTERING_REALITY_DOWNLOADS_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    crate::updater::downloads_dir()
}

pub fn crash_filename(secs: i64, pid: u32, attempt: u32) -> String {
    // "2026-12-27 01:38:23 UTC" -> 20261227-013823
    let ts = format_timestamp(secs);
    let stamp: String = ts.chars().filter(|c| c.is_ascii_digit()).take(14).collect();
    let (date, time) = stamp.split_at(8.min(stamp.len()));
    if attempt == 0 {
        format!("MasteringReality-crash-{date}-{time}.log")
    } else {
        format!("MasteringReality-crash-{date}-{time}-{pid}-{attempt}.log")
    }
}

/// Last `max_lines` lines of the log file plus any queued
/// lines not yet flushed. try_lock only (crash path).
fn recent_log_tail(max_lines: usize) -> String {
    let mut lines: Vec<String> = std::fs::read_to_string(log_path())
        .unwrap_or_default().lines().map(str::to_string).collect();
    if let Ok(pending) = PENDING.try_lock() {
        lines.extend(pending.iter().cloned());
    }
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

pub fn crash_report_text(version: &str, panic_msg: &str, location: &str,
                         thread: &str, backtrace: &str, tail: &str) -> String {
    format!(
        "{}\n\
         Mastering Reality crash report\n\
         time: {}\n\
         version: v{version} build {BUILD} ({}/{})\n\
         format: {}\n\
         host: {}\n\
         thread: {thread}\n\
         diagnostics logging: {}\n\n\
         panic: {panic_msg}\n\
         location: {location}\n\n\
         backtrace:\n{backtrace}\n\n\
         recent log (last lines):\n{tail}\n",
        health_line("MasteringReality", version),
        timestamp_now(), std::env::consts::OS, std::env::consts::ARCH,
        format_label(), host_exe_name(),
        if enabled() { "on" } else { "off" })
}

/// Write `text` as a new crash file in `dir`; never overwrites
/// (create_new, suffixing on collision). Returns the file name.
pub fn write_crash_report(dir: &std::path::Path, text: &str)
    -> std::io::Result<String>
{
    std::fs::create_dir_all(dir)?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64).unwrap_or(0);
    for attempt in 0..100u32 {
        let name = crash_filename(secs, std::process::id(), attempt);
        match std::fs::OpenOptions::new().write(true).create_new(true)
            .open(dir.join(&name)) {
            Ok(mut f) => {
                f.write_all(text.as_bytes())?;
                return Ok(name);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists,
        "crash report name collision"))
}

/// Install the crash-report panic hook once per process. The
/// previous hook (the host's, in a plugin) is chained after
/// our best-effort write; the hook itself never panics and a
/// re-entrant panic while writing is ignored.
pub fn install_panic_hook(version: &str) {
    let version = version.to_string();
    CRASH_HOOK.get_or_init(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !CRASH_WRITING.swap(true, Ordering::SeqCst) {
                let _ = std::panic::catch_unwind(
                    std::panic::AssertUnwindSafe(|| {
                        let msg = info.payload().downcast_ref::<&str>()
                            .map(|s| s.to_string())
                            .or_else(|| info.payload()
                                .downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "unknown panic payload".into());
                        let location = info.location()
                            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                            .unwrap_or_else(|| "unknown".into());
                        let thread = std::thread::current().name()
                            .unwrap_or("unnamed").to_string();
                        let bt = std::backtrace::Backtrace::force_capture();
                        let backtrace = format!("{bt}");
                        let tail = recent_log_tail(120);
                        let text = crash_report_text(&version, &msg,
                            &location, &thread, &backtrace, &tail);
                        match write_crash_report(&downloads_dir(), &text) {
                            Ok(name) => error(format!(
                                "panic: {msg} ({location}); crash report saved to Downloads/{name}")),
                            Err(e) => error(format!(
                                "panic: {msg} ({location}); crash report to Downloads failed: {e}")),
                        }
                        flush_crash();
                    }));
                CRASH_WRITING.store(false, Ordering::SeqCst);
            }
            previous(info);
        }));
    });
}


// ---- Session / environment instrumentation ----

static SESSION_START: OnceLock<std::time::Instant> = OnceLock::new();

/// Mark session start (first call wins) for duration logging.
pub fn mark_session_start() {
    let _ = SESSION_START.get_or_init(std::time::Instant::now);
}

pub fn session_elapsed_secs() -> u64 {
    SESSION_START.get().map(|t| t.elapsed().as_secs()).unwrap_or(0)
}

/// OS version string for the startup line and health line
/// (best-effort; "unknown" when unavailable). Cached: the
/// macOS probe spawns sw_vers and must not repeat per share.
pub fn os_version() -> String {
    OS_VERSION_CACHE.get_or_init(os_version_uncached).clone()
}

fn os_version_uncached() -> String {
    #[cfg(windows)]
    {
        // RtlGetVersion directly — no cmd /c ver child.
        #[repr(C)]
        struct OsVersionInfoW {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            csd: [u16; 128],
        }
        #[link(name = "ntdll")]
        extern "system" {
            fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
        }
        let mut info = OsVersionInfoW {
            size: std::mem::size_of::<OsVersionInfoW>() as u32,
            major: 0, minor: 0, build: 0, platform: 0,
            csd: [0; 128],
        };
        if unsafe { RtlGetVersion(&mut info) } == 0 {
            return format!("Windows {}.{}.{}",
                           info.major, info.minor, info.build);
        }
        "Windows (version unknown)".into()
    }
    #[cfg(target_os = "macos")]
    {
        let spawned = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .stdout(std::process::Stdio::piped()).spawn();
        log_spawn("os-version", "sw_vers",
                  &["-productVersion".into()], spawn_flags(),
                  spawned.as_ref().ok().map(|c| c.id()));
        if let Ok(out) = spawned.and_then(|c| c.wait_with_output()) {
            let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !v.is_empty() { return format!("macOS {v}"); }
        }
        "macOS (version unknown)".into()
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::fs::read_to_string("/etc/os-release").ok()
            .and_then(|text| text.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .map(|v| v.trim_matches('"').to_string()))
            .unwrap_or_else(|| "unknown OS".into())
    }
}

/// Short form of an update asset fingerprint
/// (`name|size|updated|sha256:digest`) for log lines: enough
/// to tell two patched builds apart without the full digest.
pub fn short_fingerprint(fingerprint: &str) -> String {
    let digest = fingerprint.rsplit('|').next().unwrap_or(fingerprint);
    let digest = digest.strip_prefix("sha256:").unwrap_or(digest);
    let size = fingerprint.split('|').nth(1).unwrap_or("?");
    format!("fp={} size={size}", &digest[..digest.len().min(12)])
}

/// Structured code for an io error: kind + raw OS error, so
/// "permission denied (5)" vs "(32) sharing violation" is
/// visible without parsing the message text.
pub fn io_error_code(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!("kind={:?} os_error={code}", e.kind()),
        None => format!("kind={:?}", e.kind()),
    }
}

// ---- Send log (prefilled GitHub issue) ----
//
// "Send log" opens this app's own GitHub repo issue form in
// the browser, prefilled with the recent log tail. Nothing is
// sent by the app: no token, no API call — the user reads the
// prefilled text, edits it, and submits (or closes the tab).
// The tail is redacted again here (paths, usernames, hosts,
// emails, IPs, token-shaped strings) and truncated so the
// whole URL stays well under browser/GitHub limits.

/// Hard cap for the prefilled issue URL.
pub const ISSUE_URL_MAX: usize = 7000;
const ISSUE_LOG_MAX_LINES: usize = 120;

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
}

/// Replace the segment after each `marker` (e.g. `\Users\`)
/// with `replacement`, keeping the rest of the path.
fn redact_segment_after(text: &str, marker: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(marker) {
        let after = pos + marker.len();
        out.push_str(&rest[..after]);
        let tail = &rest[after..];
        let seg_len = tail
            .find(|c: char| matches!(c, '\\' | '/' | ' ' | '\t' | '"' | '\''))
            .unwrap_or(tail.len());
        if seg_len == 0 {
            rest = tail;
            continue;
        }
        out.push_str(replacement);
        rest = &tail[seg_len..];
    }
    out.push_str(rest);
    out
}

/// Redact a log tail for a public GitHub issue. Pure apart
/// from reading the home/profile env vars for exact matches.
pub fn redact_for_issue(text: &str) -> String {
    let mut out = text.to_string();
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(var) {
            if home.len() > 3 {
                out = out.replace(&home, "~");
                out = out.replace(&home.replace('\\', "/"), "~");
            }
        }
    }
    out = redact_segment_after(&out, "\\Users\\", "<user>");
    out = redact_segment_after(&out, "/Users/", "<user>");
    out = redact_segment_after(&out, "/home/", "<user>");
    // UNC host: \\host\share -> \\<host>\share
    out = redact_segment_after(&out, "\\\\", "<host>");
    // Token-shaped strings and bearer tokens.
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_",
                   "github_pat_", "sk-", "xoxb-", "xoxp-"] {
        let mut cleaned = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(pos) = rest.find(prefix) {
            cleaned.push_str(&rest[..pos]);
            cleaned.push_str("<redacted>");
            let tail = &rest[pos + prefix.len()..];
            let skip = tail.find(|c: char| !is_token_char(c))
                .unwrap_or(tail.len());
            rest = &tail[skip..];
        }
        cleaned.push_str(rest);
        out = cleaned;
    }
    // Emails and non-localhost IPv4 addresses, word by word.
    let mut cleaned = String::with_capacity(out.len());
    for (i, word) in out.split(' ').enumerate() {
        if i > 0 { cleaned.push(' '); }
        let core = word.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';'));
        let is_email = core.contains('@')
            && core.rsplit('@').next().map(|d| d.contains('.')).unwrap_or(false);
        let is_ip = {
            let parts: Vec<&str> = core.split('.').collect();
            parts.len() == 4 && core != "127.0.0.1"
                && parts.iter().all(|p| !p.is_empty() && p.len() <= 3
                    && p.chars().all(|c| c.is_ascii_digit()))
        };
        if is_email {
            cleaned.push_str("<email>");
        } else if is_ip {
            cleaned.push_str("<ip>");
        } else {
            cleaned.push_str(word);
        }
    }
    // Backticks would break the code fence in the issue body;
    // control chars have no place in it either.
    cleaned.chars()
        .map(|c| if c == '`' { '\'' } else { c })
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9'
            | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Prefilled new-issue URL for `repo` ("owner/name") carrying
/// the redacted, truncated tail of `log_text`. Pure.
pub fn issue_url(repo: &str, app: &str, version: &str, log_text: &str) -> String {
    let redacted = redact_for_issue(log_text);
    let lines: Vec<&str> = redacted.lines().collect();
    let start = lines.len().saturating_sub(ISSUE_LOG_MAX_LINES);
    let mut tail = lines[start..].join("\n");
    if tail.trim().is_empty() {
        tail = "(log was empty — diagnostics logging may be off)".into();
    }
    let truncated_note = if start > 0 {
        format!(" (last {} of {} lines)", lines.len() - start, lines.len())
    } else {
        String::new()
    };
    let title = format!("Bug report ({app} v{version})");
    loop {
        let body = format!(
            "{}\nDescribe what happened:\n\n\n---\n\
             App: {app} v{version} ({}/{})\n\
             Diagnostics log{truncated_note}, redacted and truncated to fit this form. \
             Please review it before submitting and delete anything you do not want to share.\n\n\
             ```\n{tail}\n```\n",
            health_line(app, version),
            std::env::consts::OS, std::env::consts::ARCH);
        let url = format!(
            "https://github.com/{repo}/issues/new?title={}&body={}",
            percent_encode(&title), percent_encode(&body));
        if url.len() <= ISSUE_URL_MAX {
            return url;
        }
        // Drop the oldest half of the tail and retry; the
        // header/footer alone always fits.
        match tail.find('\n') {
            Some(_) => {
                let cut = tail.len() / 2;
                let nl = tail[cut..].find('\n').map(|i| cut + i + 1)
                    .unwrap_or(tail.len());
                tail = format!("(truncated)\n{}", &tail[nl..]);
            }
            None => {
                tail = "(log truncated to fit)".into();
            }
        }
    }
}

/// Open `url` in the default browser. ShellExecuteW on
/// Windows (no the rundll host/cmd child), so `&` in the query
/// cannot split a command line.
pub fn open_browser(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        log_spawn("send-log-browser", "shell32-ShellExecute",
                  &[url.to_string()], "SW_SHOWNORMAL", None);
        return shell_execute_open(url)
            .map_err(|e| format!("could not open the browser: {e}"));
    }
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let spawned = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(not(windows))]
    {
        let exe = if cfg!(target_os = "macos") { "open" }
            else { "xdg-open" };
        log_spawn("send-log-browser", exe, &[url.to_string()],
                  spawn_flags(),
                  spawned.as_ref().ok().map(|c| c.id()));
        spawned.map(|_| ())
            .map_err(|e| format!("could not open the browser: {e}"))
    }
}

/// Open the prefilled GitHub issue form with the log tail.
/// Works from the standalone and the plugin: it only opens a
/// browser tab, the user reviews and submits.
pub fn send_log(version: &str) -> Result<(), String> {
    let url = issue_url("shawnrodis/MasteringReality",
        "Mastering Reality", version, &raw_log_text());
    open_browser(&url)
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
    fn repeat_throttle_and_helper_log_rotation() {
        let mut t = RepeatThrottle::default();
        assert_eq!(t.decide("a", true), (true, 0));
        assert_eq!(t.decide("a", true), (false, 0));
        assert_eq!(t.decide("b", true), (true, 1));
        assert_eq!(t.decide("b", false), (true, 0));
        let dir = std::env::temp_dir()
            .join(format!("mr-helper-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("update-helper.log");
        std::fs::write(dir.join("update-helper.log.1"), b"old").unwrap();
        std::fs::write(&path, vec![b'x'; 64]).unwrap();
        rotate_file_if_large(&path, 64);
        assert!(!path.exists());
        assert_eq!(std::fs::read(dir.join("update-helper.log.1"))
            .unwrap().len(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_report_never_overwrites_and_names_timestamp() {
        assert_eq!(crash_filename(1_797_698_815, 42, 0),
                   "MasteringReality-crash-20261219-164655.log");
        let dir = std::env::temp_dir()
            .join(format!("mr-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = write_crash_report(&dir, "first\n").unwrap();
        let second = write_crash_report(&dir, "second\n").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read_to_string(dir.join(&first)).unwrap(), "first\n");
        assert_eq!(std::fs::read_to_string(dir.join(&second)).unwrap(), "second\n");
        let text = crash_report_text("0.2.5", "boom", "src/x.rs:1:1",
                                     "main", "bt", "tail-line");
        assert!(text.contains("version: v0.2.5 build "));
        assert!(text.contains("panic: boom"));
        assert!(text.contains("tail-line"));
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
    #[test]
    fn issue_url_redacts_and_caps() {
        let log = "open C:\\Users\\someone\\Music\\track.wav failed\n\
                   mail me at person@example.com from 192.168.1.20 token ghp_abc123XYZ\n\
                   unc \\\\fileserver\\share\\x.wav and /Users/someone/y.wav\n";
        let url = issue_url("shawnrodis/Example", "Example", "1.2.3", log);
        assert!(url.starts_with(
            "https://github.com/shawnrodis/Example/issues/new?title="));
        for leaked in ["someone", "person@example.com", "192.168.1.20",
                       "ghp_abc123XYZ", "fileserver"] {
            assert!(!url.contains(leaked), "leaked {leaked}: {url}");
        }
        assert!(url.len() <= ISSUE_URL_MAX);
        // Huge log: tail is truncated, URL still fits, newest kept.
        let big: String = (0..5000)
            .map(|i| format!("line {i} some diagnostics text here\n"))
            .collect();
        let url = issue_url("shawnrodis/Example", "Example", "1.2.3", &big);
        assert!(url.len() <= ISSUE_URL_MAX, "url {} chars", url.len());
        assert!(url.contains("line%204999"));
        assert!(!url.contains("line%200%20"));
        // Empty log still opens a usable form.
        let url = issue_url("shawnrodis/Example", "Example", "1.2.3", "");
        assert!(url.contains("log%20was%20empty"));
    }

    #[test]
    fn copy_payload_keeps_newest_whole_lines_sanitized() {
        // ~2000 lines of ~40 chars: far over the budget, so
        // only the newest whole lines survive, header first.
        let log: String = (0..2000)
            .map(|i| format!("2026-12-28 line {i:04} some diagnostics text\n"))
            .collect();
        let out = copy_payload(&log, "2026-12-28 16:00:00 UTC");
        assert!(out.text.chars().count() <= COPY_LOG_MAX_CHARS,
                "{} chars", out.text.chars().count());
        assert_eq!(out.total_lines, 2000);
        assert!(out.lines > 100 && out.lines < 2000);
        let mut lines = out.text.lines();
        assert!(lines.next().unwrap().starts_with(
            "health: app=MasteringReality version=v"),
            "health line first: {}", out.text);
        assert_eq!(lines.next().unwrap(), format!(
            "Mastering Reality diagnostics (copied 2026-12-28 16:00:00 UTC, \
             newest {} of 2000 lines)", out.lines));
        // Whole lines only, oldest kept is intact, newest last.
        let body: Vec<&str> = lines.collect();
        assert_eq!(body.len(), out.lines);
        assert_eq!(body[0], format!(
            "2026-12-28 line {:04} some diagnostics text",
            2000 - out.lines));
        assert_eq!(body[out.lines - 1],
                   "2026-12-28 line 1999 some diagnostics text");
        // Short log: everything kept, still sanitized.
        let out = copy_payload(
            "open C:\\Users\\someone\\track.wav token ghp_abc123XYZ\nsecond\n",
            "2026-12-28 16:00:00 UTC");
        assert_eq!((out.lines, out.total_lines), (2, 2));
        assert!(!out.text.contains("someone"), "{}", out.text);
        assert!(!out.text.contains("ghp_abc123XYZ"), "{}", out.text);
        assert!(out.text.contains("newest 2 of 2 lines"));
        // Empty log still pastes something explanatory.
        let out = copy_payload("", "2026-12-28 16:00:00 UTC");
        assert_eq!((out.lines, out.total_lines), (0, 0));
        assert!(out.text.contains("newest 0 of 0 lines"));
        assert!(out.text.contains("log was empty"));
    }

    #[test]
    fn spawn_args_are_sanitized() {
        // Prefilled-issue URL: query (the log itself) dropped.
        let args = vec![
            "url.dll,FileProtocolHandler".to_string(),
            "https://github.com/shawnrodis/MasteringReality/issues/new?title=x&body=secret-log".to_string(),
            "C:\\Users\\someone\\AppData\\Local\\Temp\\helper.ps1".to_string(),
        ];
        let out = sanitize_spawn_args(&args);
        assert!(out.contains(
            "https://github.com/shawnrodis/MasteringReality/issues/new"),
            "{out}");
        assert!(!out.contains("secret-log"), "{out}");
        assert!(!out.contains("someone"), "{out}");
        assert!(out.contains("helper.ps1"), "{out}");
    }

    #[test]
    fn downloads_export_is_timestamped_and_pruned() {
        let dir = std::env::temp_dir().join(format!(
            "mr-export-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("MASTERING_REALITY_DOWNLOADS_DIR",
                          &dir);
        std::env::set_var("MASTERING_REALITY_LOG_DIR", &dir);
        let name = export_to_downloads("0.2.5", "test export")
            .unwrap();
        assert!(name.starts_with(
            "MasteringReality-diagnostics-"), "{name}");
        assert!(name.ends_with(".log"));
        let text = std::fs::read_to_string(dir.join(&name))
            .unwrap();
        assert!(text.lines().next().unwrap().starts_with(
            "health: app=MasteringReality version=v0.2.5"),
            "health line first: {text}");
        assert!(text.contains("reason: test export"));
        assert!(text.contains("version: v0.2.5"));
        // Prune keeps the newest 10.
        for i in 0..12 {
            std::fs::write(dir.join(format!(
                "MasteringReality-diagnostics-20260101-0000{i:02}.log")),
                "x").unwrap();
        }
        prune_downloads_exports(&dir, 10);
        let count = std::fs::read_dir(&dir).unwrap().flatten()
            .filter(|e| e.file_name().to_string_lossy()
                .starts_with("MasteringReality-diagnostics-"))
            .count();
        assert_eq!(count, 10);
        std::env::remove_var("MASTERING_REALITY_DOWNLOADS_DIR");
        std::env::remove_var("MASTERING_REALITY_LOG_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn instrumentation_helpers() {
        assert_eq!(
            short_fingerprint("App-Setup-1.0.exe|12345|2026-12-27T00:00:00Z|sha256:abcdef0123456789"),
            "fp=abcdef012345 size=12345");
        assert_eq!(short_fingerprint(""), "fp= size=?");
        let e = std::io::Error::from_raw_os_error(5);
        assert!(io_error_code(&e).contains("os_error=5"));
        mark_session_start();
        assert!(session_elapsed_secs() < 60);
        assert!(!os_version().is_empty());
    }

    #[test]
    fn health_preflight_and_stall_watchdog() {
        let h = health_line_with("Mastering Reality", "0.2.5",
            "abc123", "Windows 10.0.26100", 95,
            "You're up to date.");
        assert!(h.starts_with(
            "health: app=MasteringReality version=v0.2.5 \
             build=abc123 os=Windows 10.0.26100 ("), "{h}");
        assert!(h.contains("uptime=95s"), "{h}");
        assert!(h.ends_with("update=You're up to date."), "{h}");
        assert!(!h.contains('\n'));
        // HTTP Date parsing + skew thresholds.
        assert_eq!(parse_http_date_epoch(
            "Wed, 30 Dec 2026 16:49:15 GMT"),
            Some(1_798_649_355));
        assert_eq!(parse_http_date_epoch("nope"), None);
        let ok = update_preflight_line(
            Some(10_000_000_000), update_needed_bytes(7_000_000),
            Some(42));
        assert!(ok.contains("disk=ok"), "{ok}");
        assert!(ok.contains("clock_skew_s=+42 clock=ok"), "{ok}");
        let bad = update_preflight_line(
            Some(1_000), update_needed_bytes(7_000_000),
            Some(-900));
        assert!(bad.contains(
            "WARNING: insufficient free disk space"), "{bad}");
        assert!(bad.contains(
            "WARNING: clock skew vs GitHub exceeds 5min"), "{bad}");
        assert!(update_preflight_line(None, 1, None)
            .contains("free_disk_bytes=unknown"));
        // Stall watchdog: >2s logs once, repeats deduped 60s.
        let mut w = FrameStallWatchdog::default();
        assert!(w.observe(1.5, 10.0).is_none());
        assert!(w.observe(3.0, 13.0).unwrap()
            .contains("ui stall: frame gap 3.0s"));
        assert!(w.observe(4.0, 17.0).is_none());
        assert!(w.observe(4.0, 21.0).is_none());
        let again = w.observe(2.5, 80.0).unwrap();
        assert!(again.contains("2 more stall(s)"), "{again}");
    }
    #[test]
    fn macos_app_dir_never_documents() {
        let home = std::path::Path::new("/home/example");
        let mac = app_dir_for(true, Some(home), Some(home));
        assert_eq!(mac, PathBuf::from(
            "/home/example/Library/Application Support/Mastering Reality"));
        assert!(!mac.components().any(|c|
            c.as_os_str() == "Documents"));
        assert_eq!(app_dir_source(&mac), "application_support");
        assert_eq!(app_dir_for(false, Some(home), Some(home)),
            PathBuf::from(
                "/home/example/Documents/Mastering Reality"));
        assert!(!app_dir_for(true, None, None)
            .components().any(|c| c.as_os_str() == "Documents"));
    }

}
