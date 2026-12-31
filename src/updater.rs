//! Standalone-only auto-update (GitHub releases) + screenshot saving.
//!
//! Standing feature set: fully automatic update by default —
//! check on every opening of the standalone app and every
//! UPDATE_CHECK_INTERVAL while it stays open, then download,
//! verify, install, and restart with no button press. Version +
//! same-version patch detection. The manual buttons stay:
//! Check for updates, Update now / Dismiss / Manual, and
//! Reinstall / patch (refuses older), plus the manual-download
//! fallback and screenshot to the real Downloads folder with a
//! stable filename. No toggle: automatic is simply how it works.
//!
//! Audio safety: if audio is actively passing through the
//! standalone when an update is found, the verified installer
//! is staged instead of killing the session mid-playback. It
//! installs once the audio has been quiet for a full minute,
//! or on the next opening, whichever comes first. The same
//! deferral applies while another app is fullscreen (manual
//! Update now bypasses every deferral). There is no rollout
//! delay: outside those quiet moments an update installs as
//! soon as it is found. During a fullscreen game the
//! download/verify still runs silently in the background
//! (no focus steal, no prompt); only the restart/install
//! exit defers to a safe moment. A
//! verified rollback copy of the current build is kept
//! before installing (same-version patches included): if
//! the new build crashes on its
//! first launch, the next launch rolls back and logs it. A
//! failed download/verify installs nothing, so the current
//! version simply keeps running. Before any install exit the editor
//! snapshots every parameter; the reopened app restores it
//! once, so unsaved knob settings survive the restart (user
//! presets and settings files are never touched by the
//! installer; a loaded reference track is not restored).
//!
//! The VST3 file is never swapped while a DAW has it loaded:
//! the installer stages the new VST3 and renames it into
//! place only if the old file is unlocked; otherwise an
//! elevated waiter (started by the installer) completes the
//! swap automatically once the DAW closes, and the
//! standalone re-checks every minute as a backstop (e.g.
//! after a reboot). The standalone itself updates first,
//! the pending VST3 swap is logged, and no button press is
//! needed either way.
//!
//! The VST3 never self-swaps: every entry point here refuses to run
//! unless MASTERING_REALITY_STANDALONE=1, which only the standalone
//! binary sets (src/main.rs). A DAW hosting the plugin therefore
//! never downloads, installs, exits, or relaunches anything.
//!
//! Patch detection: a same-version patch replaces the installer
//! asset on the existing release, so the version alone cannot see
//! it. The asset fingerprint `name|size|updated_at|digest` of the
//! installed build is remembered in the state dir; when the latest
//! release has the same version but a different fingerprint, a
//! patch is offered. The first check at a given version records
//! the then-current fingerprint as the baseline (that is the build
//! just installed), so a fresh install is never nagged about
//! itself. A baseline left by another version (a manual upgrade
//! with no pending fingerprint) is stale: it is discarded and
//! re-recorded for the current version instead of reading as a
//! same-version patch forever. Automatic install is fail-closed
//! on integrity: a release asset with no `sha256:` digest is
//! never downloaded and run — the user is pointed at Manual.
//! A pending fingerprint is written before an install
//! starts and promoted on the next opening if the install was
//! done manually; the silent helper records the fingerprint
//! itself, but only after the installer succeeds. Two guards
//! keep automatic install from nagging or looping: a build
//! that crashed on first launch and was rolled back is not
//! auto-installed again for a day (that exact asset
//! fingerprint only, expiring within 24 hours; a re-patched
//! asset or a newer version still installs, Reinstall /
//! patch forces it, and a successful install clears the
//! record), and a declined/failed install backs that exact
//! asset off for a day (Update now bypasses). If the
//! installed fingerprint already equals the pending one, the
//! install landed (a second instance can race the helper's
//! bookkeeping and leave a stale failure note behind): that
//! is success, the pending record is claimed and cleared
//! atomically, and no failure note or diagnostics export is
//! produced for it.
//!
//! Launching Reality catalog authority: when Launching
//! Reality publishes a fresh catalog state (Documents/
//! Launching Reality/state.json on Windows; on macOS
//! only ~/Library/Application Support/Launching Reality/
//! state.json, never Documents; LAUNCHING_REALITY_DIR
//! overrides the folder) that already covers this app as
//! current or owed, the background opening/periodic check
//! skips its own GitHub request and lets the launcher own
//! the catalog. Absent, stale, or unknown state changes
//! nothing: the standalone check runs exactly as before.
//! Explicit Check for updates / Reinstall / patch presses
//! always go to GitHub; only the background check defers.

use std::path::{Path, PathBuf};

pub const REPO: &str = "shawnrodis/MasteringReality";
const INSTALLED_FILE: &str = "installed-fingerprint.txt";
const PENDING_FILE: &str = "pending-fingerprint.txt";
const FAILURE_FILE: &str = "update-failure.txt";
const STAGED_FILE: &str = "staged-update.txt";
const SNAPSHOT_FILE: &str = "update-state-snapshot.json";
const LAST_SEEN_FILE: &str = "last-seen-version.txt";
const FIRST_LAUNCH_FILE: &str = "pending-first-launch.txt";
const ROLLED_BACK_FILE: &str = "rolled-back-fingerprint.txt";
const BACKOFF_FILE: &str = "update-backoff.txt";
const CATALOG_FILE: &str = "catalog-cache.json";

/// Auto-install guards (rolled-back quarantine, declined/
/// failed backoff) hold one exact asset fingerprint for at
/// most this long — 24 hours, never permanent.
pub const GUARD_MAX_SECS: i64 = 24 * 60 * 60;

/// Periodic check cadence while the standalone stays open.
/// One small GitHub API request per interval from a sleeping
/// thread: negligible CPU, network, and battery.
pub const UPDATE_CHECK_INTERVAL: std::time::Duration =
    std::time::Duration::from_secs(6 * 60 * 60);

/// Periodic interval with up to ~5 minutes of jitter added
/// (never subtracted, so checks never get more frequent
/// than the base cadence). Spreads the fleet's background
/// GitHub checks out instead of landing them together.
/// Pure: the caller supplies the seed.
pub fn jittered_periodic_interval(seed: u64) -> std::time::Duration {
    UPDATE_CHECK_INTERVAL
        + std::time::Duration::from_secs(seed % 301)
}

/// How long audio must stay quiet before a staged update
/// installs itself mid-session.
pub const STAGED_QUIET: std::time::Duration =
    std::time::Duration::from_secs(60);

/// Audio counts as active when the live input peak or the
/// post-chain momentary loudness is above -60 dB (silence
/// reads -70). Pure so the staging decision is unit-tested.
pub fn audio_active(live_input_peak_db: f32, momentary_db: f32) -> bool {
    live_input_peak_db > -60.0 || momentary_db > -60.0
}

/// Standalone detection is exact: only the value "1" counts, so a
/// stray MASTERING_REALITY_STANDALONE=0 (or anything else) in a DAW
/// process environment can never enable self-update in the VST3.
pub fn standalone_from(value: Option<&str>) -> bool {
    value == Some("1")
}

pub fn is_standalone() -> bool {
    standalone_from(std::env::var("MASTERING_REALITY_STANDALONE").ok().as_deref())
}

fn require_standalone() -> Result<(), String> {
    if is_standalone() {
        Ok(())
    } else {
        Err("updates are standalone-only; the VST3 never updates itself".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub installer_name: String,
    pub installer_url: String,
    pub html_url: String,
    pub size: u64,
    pub updated_at: String,
    pub digest: String,
}

impl ReleaseInfo {
    /// Patch fingerprint: `name|size|updated_at|digest`. Any
    /// same-version asset swap changes at least one field.
    pub fn fingerprint(&self) -> String {
        format!("{}|{}|{}|{}",
                self.installer_name, self.size, self.updated_at, self.digest)
    }
}

fn version_parts(v: &str) -> Option<Vec<u32>> {
    if v.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for p in v.split('.') {
        if p.is_empty() {
            return None;
        }
        parts.push(p.parse::<u32>().ok()?);
    }
    Some(parts)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, b) = match (version_parts(candidate), version_parts(current)) {
        (Some(a), Some(b)) => (a, b),
        _ => return false,
    };
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0),
                      b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The release asset this platform installs from: the NSIS
/// installer on Windows, the app+VST3 DMG on macOS (beta).
pub fn expected_asset_name(version: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        format!("MasteringReality-macOS-v{version}.dmg")
    }
    #[cfg(not(target_os = "macos"))]
    {
        format!("MasteringReality-Setup-{version}.exe")
    }
}

/// Parse a GitHub "latest release" JSON payload. The asset
/// must be the expected one for this platform (or the single
/// asset of that kind) served from this repo's release
/// downloads; anything else is refused rather than
/// downloaded and run.
pub fn parse_release(json: &serde_json::Value) -> Result<ReleaseInfo, String> {
    if json["draft"].as_bool().unwrap_or(false)
        || json["prerelease"].as_bool().unwrap_or(false) {
        // /releases/latest should never return these; if it
        // ever does, a draft/prerelease is never installed.
        return Err(format!(
            "release {} is draft/prerelease, refused",
            json["tag_name"].as_str().unwrap_or("?")));
    }
    let tag = json["tag_name"].as_str()
        .ok_or("latest release has no tag")?.trim();
    let version = tag.strip_prefix('v').unwrap_or(tag).to_string();
    if version_parts(&version).map(|p| p.len()).unwrap_or(0) < 2 {
        return Err(format!("latest release tag {tag:?} is not a version"));
    }
    let assets = json["assets"].as_array()
        .ok_or("latest release has no assets")?;
    let expected = expected_asset_name(&version);
    // Exact asset only: a fuzzy single-candidate fallback
    // could fingerprint (and install) another version's
    // installer left on the release.
    let asset = assets.iter()
        .find(|a| a["name"].as_str() == Some(expected.as_str()))
        .ok_or_else(|| format!(
            "release v{version} has no {expected} asset"))?;
    let installer_name = asset["name"].as_str().unwrap_or("").to_string();
    if installer_name.contains('/') || installer_name.contains('\\') {
        return Err("installer asset name is not a plain filename".into());
    }
    let installer_url = asset["browser_download_url"].as_str()
        .unwrap_or("").to_string();
    let url_prefix = format!(
        "https://github.com/{REPO}/releases/download/");
    if !installer_url.starts_with(&url_prefix) {
        return Err("installer asset is not served from this repo's releases".into());
    }
    Ok(ReleaseInfo {
        html_url: format!("https://github.com/{REPO}/releases/tag/v{version}"),
        version,
        installer_name,
        installer_url,
        size: asset["size"].as_u64().unwrap_or(0),
        updated_at: asset["updated_at"].as_str().unwrap_or("").to_string(),
        digest: asset["digest"].as_str().unwrap_or("").to_string(),
    })
}

pub fn fetch_release_tag(version: &str) -> Result<ReleaseInfo, String> {
    let url = format!(
        "https://api.github.com/repos/{REPO}/releases/tags/v{version}");
    fetch_release_url(&url)
}

pub fn fetch_latest() -> Result<ReleaseInfo, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    fetch_release_url(&url)
}

/// Cached release catalog: ETag for conditional requests
/// (304s cost no rate limit), when it was fetched, and when
/// it last answered successfully. A failed/rate-limited
/// check leaves all three untouched, so "how stale is what
/// we know" is always answerable from the log.
struct CatalogCache {
    url: String,
    etag: String,
    fetched_epoch: i64,
    last_success_epoch: i64,
    info: ReleaseInfo,
}

fn catalog_path() -> PathBuf { state_dir().join(CATALOG_FILE) }

fn read_catalog() -> Option<CatalogCache> {
    let v: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(catalog_path()).ok()?).ok()?;
    let r = &v["release"];
    Some(CatalogCache {
        url: v["url"].as_str()?.to_string(),
        etag: v["etag"].as_str().unwrap_or_default().to_string(),
        fetched_epoch: v["fetched_epoch"].as_i64().unwrap_or(0),
        last_success_epoch:
            v["last_success_epoch"].as_i64().unwrap_or(0),
        info: ReleaseInfo {
            version: r["version"].as_str()?.to_string(),
            installer_name: r["installer_name"].as_str()?.to_string(),
            installer_url: r["installer_url"].as_str()?.to_string(),
            html_url: r["html_url"].as_str()?.to_string(),
            size: r["size"].as_u64().unwrap_or(0),
            updated_at: r["updated_at"].as_str()
                .unwrap_or_default().to_string(),
            digest: r["digest"].as_str()
                .unwrap_or_default().to_string(),
        },
    })
}

fn write_catalog(c: &CatalogCache) {
    let _ = std::fs::create_dir_all(state_dir());
    let _ = std::fs::write(catalog_path(), serde_json::json!({
        "url": c.url, "etag": c.etag,
        "fetched_epoch": c.fetched_epoch,
        "last_success_epoch": c.last_success_epoch,
        "release": {
            "version": c.info.version,
            "installer_name": c.info.installer_name,
            "installer_url": c.info.installer_url,
            "html_url": c.info.html_url,
            "size": c.info.size,
            "updated_at": c.info.updated_at,
            "digest": c.info.digest,
        },
    }).to_string());
}

/// Age of the cached catalog in seconds, if ever fetched.
pub fn catalog_age_secs() -> Option<i64> {
    let fetched = read_catalog()?.fetched_epoch;
    if fetched <= 0 { return None; }
    Some((unix_now() - fetched).max(0))
}

/// When the catalog last answered (epoch, 0 = never/unknown).
pub fn catalog_last_success_epoch() -> i64 {
    read_catalog().map(|c| c.last_success_epoch).unwrap_or(0)
}

fn catalog_state_suffix() -> String {
    format!(
        "catalog_age_s={} last_success_epoch={}",
        catalog_age_secs().map(|s| s.to_string())
            .unwrap_or_else(|| "unknown".into()),
        catalog_last_success_epoch())
}

fn fetch_release_url(url: &str) -> Result<ReleaseInfo, String> {
    // Bound the helper logs before any helper can append to
    // them again (helpers append to them).
    crate::diag::rotate_file_if_large(
        &state_dir().join("update-helper.log"),
        crate::diag::MAX_LOG_BYTES);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(30))
        .build();
    let cache = read_catalog().filter(|c| c.url == url);
    let mut req = agent.get(url)
        .set("User-Agent", "MasteringReality")
        .set("Accept", "application/vnd.github+json");
    if let Some(c) = &cache {
        if !c.etag.is_empty() {
            req = req.set("If-None-Match", &c.etag);
        }
    }
    let resp = match req.call() {
        Ok(r) => r,
        Err(ureq::Error::Status(code, r)) => {
            crate::diag::record_clock_skew(r.header("date"));
            // No Retry-After / X-RateLimit-Reset means the
            // reset is unknown (a bare 403 may not even be a
            // rate limit): log it as unknown, not as a wait.
            let reset = r.header("retry-after")
                .and_then(|s| s.trim().parse::<i64>().ok())
                .map(|s| format!("{s}s"))
                .or_else(|| r.header("x-ratelimit-reset")
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .map(|epoch| format!(
                        "{}s", (epoch - unix_now()).max(0))))
                .unwrap_or_else(|| "unknown".into());
            return Err(format!(
                "update check HTTP {code} catalog_state=unknown \
                 rate_limit_reset={reset} {}",
                catalog_state_suffix()));
        }
        Err(other) => return Err(format!(
            "update check transport error: {other} \
             catalog_state=unknown {}", catalog_state_suffix())),
    };
    crate::diag::record_clock_skew(resp.header("date"));
    if resp.status() == 304 {
        return match cache {
            Some(mut c) => {
                // The catalog confirmed itself current just
                // now: refresh its age, keep the ETag.
                c.fetched_epoch = unix_now();
                c.last_success_epoch = c.fetched_epoch;
                write_catalog(&c);
                crate::diag::log_line(format!(
                    "update catalog not_modified=true \
                     catalog_age_s=0 last_success_epoch={} \
                     fingerprint={}",
                    c.last_success_epoch,
                    crate::diag::short_fingerprint(
                        &c.info.fingerprint())));
                Ok(c.info)
            }
            None => Err(
                "update check HTTP 304 without cache \
                 catalog_state=unknown".into()),
        };
    }
    let etag = resp.header("etag").unwrap_or_default().to_string();
    let json: serde_json::Value =
        resp.into_json().map_err(|e| e.to_string())?;
    let info = parse_release(&json)?;
    let now = unix_now();
    write_catalog(&CatalogCache {
        url: url.to_string(), etag,
        fetched_epoch: now, last_success_epoch: now,
        info: info.clone(),
    });
    crate::diag::log_line(format!(
        "update catalog fetched catalog_age_s=0 \
         last_success_epoch={now} fingerprint={}",
        crate::diag::short_fingerprint(&info.fingerprint())));
    Ok(info)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateKind {
    UpToDate,
    NewVersion,
    /// Same version, different installer fingerprint: a patch
    /// was swapped onto the existing release.
    Patch,
    /// Latest release is older than this copy; never downgrade.
    Older,
}

#[derive(Clone, Debug)]
pub struct CheckOutcome {
    pub info: ReleaseInfo,
    pub kind: UpdateKind,
    pub message: String,
}

impl CheckOutcome {
    pub fn available(&self) -> bool {
        matches!(self.kind, UpdateKind::NewVersion | UpdateKind::Patch)
    }
}

pub fn decide(current: &str, info: &ReleaseInfo,
              baseline: Option<&str>) -> UpdateKind {
    if is_newer(&info.version, current) {
        UpdateKind::NewVersion
    } else if is_newer(current, &info.version) {
        UpdateKind::Older
    } else {
        match baseline {
            Some(fp) if fp != info.fingerprint() => UpdateKind::Patch,
            _ => UpdateKind::UpToDate,
        }
    }
}

fn outcome(current: &str, info: ReleaseInfo, kind: UpdateKind) -> CheckOutcome {
    let message = match kind {
        UpdateKind::NewVersion => format!(
            "Version {} is available (you have {}).",
            info.version, current),
        UpdateKind::Patch => format!(
            "A patched build of version {} is available.",
            info.version),
        UpdateKind::UpToDate =>
            format!("You're up to date (version {}).", current),
        UpdateKind::Older => format!(
            "Latest release {} is older than this copy ({}) \
             — not downgrading.", info.version, current),
    };
    CheckOutcome { info, kind, message }
}

/// Where the installed/pending fingerprint and failure note live.
/// %LOCALAPPDATA%\MasteringReality on Windows; the helper script
/// is handed this absolute path, so it writes to the right user's
/// folder even when the installer itself runs elevated.
pub fn state_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("MASTERING_REALITY_UPDATE_STATE_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.is_empty() {
                return PathBuf::from(local).join("MasteringReality");
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home)
                    .join("Library/Application Support/MasteringReality");
            }
        }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("mastering-reality");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/mastering-reality");
    }
    std::env::temp_dir().join("MasteringReality")
}

fn read_trimmed(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

fn write_state(dir: &Path, name: &str, contents: &str) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(name), contents).map_err(|e| e.to_string())
}

pub fn record_pending_in(dir: &Path, info: &ReleaseInfo) -> Result<(), String> {
    write_state(dir, PENDING_FILE, &info.fingerprint())
}

pub fn record_installed_in(dir: &Path, fingerprint: &str) -> Result<(), String> {
    write_state(dir, INSTALLED_FILE, fingerprint)?;
    let _ = std::fs::remove_file(dir.join(PENDING_FILE));
    let _ = std::fs::remove_file(dir.join(FAILURE_FILE));
    // A successful install clears both auto-install guards
    // (the silent helpers do the same on their success path).
    let _ = std::fs::remove_file(dir.join(BACKOFF_FILE));
    let _ = std::fs::remove_file(dir.join(ROLLED_BACK_FILE));
    Ok(())
}

/// Atomically claim a state file by renaming it to a unique
/// sibling: exactly one instance wins the rename, every
/// other instance (and every repeat call) sees it already
/// gone. Returns the claimed contents, trimmed, or None
/// when the file was absent or already claimed. The claimed
/// file is always removed, so claiming is idempotent and
/// leaves nothing behind.
fn claim_state_file(dir: &Path, name: &str) -> Option<String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let claimed = dir.join(format!(
        "{name}.claimed-{}-{}",
        std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
    if std::fs::rename(dir.join(name), &claimed).is_err() {
        return None;
    }
    let contents = read_trimmed(&claimed);
    let _ = std::fs::remove_file(&claimed);
    contents
}

/// Read (and clear) the failure note the install helper left, so
/// a declined UAC prompt or a locked VST3 is explained on the
/// next opening instead of failing silently. The claim is
/// atomic, so a second instance never reports the same note.
pub fn take_failure_note_in(dir: &Path) -> Option<String> {
    claim_state_file(dir, FAILURE_FILE)
}

pub fn take_failure_note() -> Option<String> {
    take_failure_note_in(&state_dir())
}

/// What a previous install attempt left behind, reconciled
/// once on opening before any failure is reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviousInstall {
    /// Nothing pending and no failure note.
    None,
    /// The pending build is the installed build: the install
    /// landed. Any failure note was stale (a second instance
    /// raced the helper's bookkeeping) and has been cleared
    /// with the pending record — success, no diagnostics
    /// export, no failure status.
    Landed(String),
    /// A real failure note from the install helper.
    Failed(String),
}

/// Pure landed test: both fingerprints recorded, non-empty,
/// and exactly equal.
pub fn installed_matches_pending(installed: Option<&str>,
                                 pending: Option<&str>) -> bool {
    match (installed.map(str::trim), pending.map(str::trim)) {
        (Some(i), Some(p)) => !i.is_empty() && i == p,
        _ => false,
    }
}

/// Reconcile the previous install attempt in `dir`.
///
/// installed_fp == pending_fp means the pending install
/// landed, whatever a leftover failure note claims: claim
/// and clear the pending record, the stale failure note,
/// and both auto-install guards (a success clears them,
/// same as `record_installed_in`), plus a staged record
/// naming that same fingerprint, and report success. Every
/// clear is an atomic claim, so two instances reconciling
/// at once — or one instance reconciling twice — clear
/// each record exactly once and never resurrect it.
///
/// Otherwise a failure note, if any, is claimed and
/// returned once for the caller to report; the pending
/// record stays for `apply_check_in` to re-offer from.
pub fn reconcile_previous_install_in(dir: &Path) -> PreviousInstall {
    let installed = read_trimmed(&dir.join(INSTALLED_FILE));
    let pending = read_trimmed(&dir.join(PENDING_FILE));
    if installed_matches_pending(installed.as_deref(),
                                 pending.as_deref()) {
        let fp = installed.unwrap_or_default();
        // Claim the pending record; a second instance may
        // already have claimed it, which is the same success.
        // If the claimed record names a different build, a
        // newer install started between the read and the
        // claim: put its pending record back (unless one is
        // already there) and fall through to the failure
        // path instead of clearing the new attempt's state.
        if let Some(claimed) = claim_state_file(dir, PENDING_FILE) {
            if claimed != fp {
                if !dir.join(PENDING_FILE).exists() {
                    let _ = write_state(dir, PENDING_FILE, &claimed);
                }
                return match take_failure_note_in(dir) {
                    Some(note) => PreviousInstall::Failed(note),
                    None => PreviousInstall::None,
                };
            }
        }
        let _ = claim_state_file(dir, FAILURE_FILE);
        let _ = claim_state_file(dir, BACKOFF_FILE);
        let _ = claim_state_file(dir, ROLLED_BACK_FILE);
        // A staging of the build that just landed is spent.
        let staged_fp = std::fs::read_to_string(dir.join(STAGED_FILE))
            .ok()
            .and_then(|t| t.lines().next().map(|l| l.trim().to_string()));
        if staged_fp.as_deref() == Some(fp.as_str()) {
            let _ = claim_state_file(dir, STAGED_FILE);
        }
        return PreviousInstall::Landed(fp);
    }
    match take_failure_note_in(dir) {
        Some(note) => PreviousInstall::Failed(note),
        None => PreviousInstall::None,
    }
}

pub fn reconcile_previous_install() -> PreviousInstall {
    reconcile_previous_install_in(&state_dir())
}

/// Where the editor writes the pre-install parameter snapshot
/// the reopened app restores once (standalone only).
pub fn state_snapshot_path() -> PathBuf {
    state_dir().join(SNAPSHOT_FILE)
}

/// Record a downloaded+verified installer as staged: it
/// installs when the audio goes quiet or on the next opening.
/// The record is the release fingerprint plus the installer
/// path, so a superseded staging is never installed.
pub fn record_staged_in(dir: &Path, info: &ReleaseInfo,
                        installer: &Path) -> Result<(), String> {
    write_state(dir, STAGED_FILE, &format!(
        "{}\n{}", info.fingerprint(), installer.to_string_lossy()))
}

/// The staged installer for exactly this release, if one was
/// staged and the file is still there. The bytes are
/// re-verified before install (see `install_staged`), so a
/// tampered or truncated staging is refused, not run.
pub fn staged_installer_in(dir: &Path, info: &ReleaseInfo)
    -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(STAGED_FILE)).ok()?;
    let mut lines = text.lines();
    if lines.next()?.trim() != info.fingerprint() {
        return None;
    }
    let path = PathBuf::from(lines.next()?.trim());
    if path.is_file() { Some(path) } else { None }
}

pub fn staged_installer(info: &ReleaseInfo) -> Option<PathBuf> {
    staged_installer_in(&state_dir(), info)
}

pub fn clear_staged_in(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(STAGED_FILE));
}

pub fn clear_staged() {
    clear_staged_in(&state_dir());
}

/// Download + verify an update and stage it for a safe-moment
/// install. Nothing is launched from here.
pub fn stage_update(info: &ReleaseInfo) -> Result<PathBuf, String> {
    require_standalone()?;
    if let Some(existing) = staged_installer(info) {
        return Ok(existing);
    }
    let installer = download_installer(info)?;
    record_staged_in(&state_dir(), info, &installer)?;
    Ok(installer)
}

/// Apply a fetched release to the remembered state: promote a
/// pending fingerprint when this copy is the build that was
/// pending (manual install finished), record the baseline on
/// first sight of the current version, then decide.
pub fn apply_check_in(dir: &Path, current: &str,
                      info: ReleaseInfo) -> CheckOutcome {
    if let Some(pending) = read_trimmed(&dir.join(PENDING_FILE)) {
        if pending == info.fingerprint() && info.version == current {
            let _ = record_installed_in(dir, &pending);
            return outcome(current, info, UpdateKind::UpToDate);
        }
        // Superseded, or the install never landed and this is
        // still the old copy: drop it and decide afresh, which
        // re-offers the update instead of suppressing it.
        let _ = std::fs::remove_file(dir.join(PENDING_FILE));
    }
    // A baseline naming another version's installer is stale
    // (manual upgrade, no pending fingerprint): comparing it
    // against this version's asset would offer a phantom patch
    // on every opening. Discard it so the check below
    // re-baselines on the current version's asset.
    let expected_name = expected_asset_name(current);
    let baseline = read_trimmed(&dir.join(INSTALLED_FILE))
        .filter(|fp| fp.split('|').next() == Some(expected_name.as_str()));
    let kind = decide(current, &info, baseline.as_deref());
    if kind == UpdateKind::UpToDate
        && info.version == current && baseline.is_none() {
        let _ = write_state(dir, INSTALLED_FILE, &info.fingerprint());
    }
    outcome(current, info, kind)
}

/// On-opening / manual update check. Standalone only.
/// Never gated by the Launching Reality deferral below:
/// an explicit Check press always asks GitHub.
pub fn check_for_update(current: &str) -> Result<CheckOutcome, String> {
    require_standalone()?;
    let info = fetch_latest()?;
    Ok(apply_check_in(&state_dir(), current, info))
}

// ---- Launching Reality catalog authority ----
//
// Launching Reality publishes its fleet catalog to
// <Documents>/Launching Reality/state.json on Windows —
// on macOS only ~/Library/Application Support/Launching
// Reality/state.json, never Documents (LAUNCHING_REALITY_DIR
// overrides):
//   { "generated_at": <epoch|RFC3339>,
//     "catalog": { "last_success_at": <epoch|RFC3339>,
//                  "stale_reason": null | "..." },
//     "apps": [ { "id": "...", "label": "...",
//                 "installed_version": "...",
//                 "latest_version": "...",
//                 "update_state": "current|owed|unknown" } ] }
// A fresh state (generated within ~20 minutes, catalog
// last successful within ~30 minutes, no stale reason)
// covering this app as current or owed is authoritative
// for the background check: skip the GitHub request.
// Anything absent, stale, malformed, or unknown defers
// nothing — the standalone check runs unchanged.

/// Freshness window for the state file itself.
pub const LR_GENERATED_MAX_AGE_SECS: i64 = 20 * 60;
/// Freshness window for the catalog's last success.
pub const LR_CATALOG_MAX_AGE_SECS: i64 = 30 * 60;
/// Clock-skew allowance for timestamps slightly ahead.
const LR_FUTURE_SKEW_SECS: i64 = 120;
/// Minimum spacing between deferral log lines in one
/// process, so a long-running standalone does not repeat
/// the same skip line every cycle.
pub const LR_LOG_THROTTLE_SECS: i64 = 30 * 60;

/// A fresh Launching Reality verdict for this app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LrDeferral {
    /// "current" or "owed", as published.
    pub update_state: String,
    pub latest_version: Option<String>,
    pub generated_age_secs: i64,
    pub catalog_age_secs: i64,
}

/// Whether a deferral may be logged again yet (pure).
pub fn lr_log_due(last_logged_epoch: Option<i64>, now: i64) -> bool {
    match last_logged_epoch {
        None => true,
        Some(last) => now - last >= LR_LOG_THROTTLE_SECS,
    }
}

/// Candidate state.json locations, in probe order. The
/// override names the folder holding it (a path already
/// ending in state.json is taken as the file itself) and
/// is exclusive. With an Application Support folder
/// (macOS) that is the only location; without one,
/// Documents only.
pub fn lr_state_candidates_from(
    override_dir: Option<&str>,
    documents: &Path,
    app_support: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(dir) = override_dir.map(str::trim)
        .filter(|d| !d.is_empty()) {
        let path = PathBuf::from(dir);
        if path.file_name().map(|n| n == "state.json")
            .unwrap_or(false) {
            return vec![path];
        }
        return vec![path.join("state.json")];
    }
    // Application Support is passed only on macOS, and
    // there it is the ONLY candidate: no Documents
    // fallback, so a missing/stale AppSupport state is
    // reported honestly instead of reading a stale
    // Documents copy (and never TCC-prompts).
    if let Some(support) = app_support {
        return vec![support.join("Launching Reality")
            .join("state.json")];
    }
    vec![documents.join("Launching Reality")
        .join("state.json")]
}

/// First candidate that exists, else the last candidate.
/// On macOS the list holds only the Application Support
/// path, so Documents is never probed at all.
pub fn pick_lr_state_path(
    candidates: &[PathBuf],
    exists: impl Fn(&Path) -> bool,
) -> PathBuf {
    for candidate in candidates {
        if exists(candidate) {
            return candidate.clone();
        }
    }
    candidates.last().cloned()
        .unwrap_or_else(|| PathBuf::from("state.json"))
}

fn documents_dir() -> PathBuf {
    #[cfg(windows)]
    {
        // The real Documents folder (registry-resolved, it
        // may be redirected), same as Downloads.
        if let Some(dir) = registry_read(
            HKCU,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
            "Personal")
        {
            if !dir.is_empty() {
                return PathBuf::from(dir);
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile).join("Documents");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Documents");
    }
    PathBuf::from(".").join("Documents")
}

pub fn lr_state_path() -> PathBuf {
    // macOS: Application Support only; documents_dir()
    // is not even called, so no Documents path is
    // constructed. Other platforms: Documents only.
    let is_macos = cfg!(target_os = "macos");
    let app_support = if is_macos {
        std::env::var("HOME").ok().map(|home| {
            PathBuf::from(home)
                .join("Library/Application Support")
        })
    } else {
        None
    };
    let documents = if is_macos {
        PathBuf::new()
    } else {
        documents_dir()
    };
    let candidates = lr_state_candidates_from(
        std::env::var("LAUNCHING_REALITY_DIR").ok().as_deref(),
        &documents,
        app_support.as_deref());
    pick_lr_state_path(&candidates, |path| path.exists())
}

/// Parse a published timestamp: epoch seconds (or
/// milliseconds) as a number or numeric string, or an
/// RFC3339 date-time. Anything else is unknown.
fn parse_epoch_value(value: &serde_json::Value) -> Option<i64> {
    if let Some(n) = value.as_i64() {
        return Some(epoch_seconds(n));
    }
    if let Some(f) = value.as_f64() {
        if f.is_finite() {
            return Some(epoch_seconds(f as i64));
        }
        return None;
    }
    let text = value.as_str()?.trim();
    if let Ok(n) = text.parse::<i64>() {
        return Some(epoch_seconds(n));
    }
    parse_rfc3339(text)
}

fn epoch_seconds(n: i64) -> i64 {
    // Milliseconds since the epoch are ~1.7e12 today,
    // seconds ~1.7e9; split well clear of both.
    if n.abs() > 100_000_000_000 { n / 1000 } else { n }
}

fn parse_rfc3339(text: &str) -> Option<i64> {
    // YYYY-MM-DD[T ]HH:MM:SS(.frac)?(Z|±HH:MM|±HHMM)?
    let bytes = text.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-' || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b't'
            && bytes[10] != b' ')
        || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> {
        text.get(from..from + len)?.parse().ok()
    };
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (hour, minute, second) =
        (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day)
        || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let mut rest = &text[19..];
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.len()
            - frac.trim_start_matches(|c: char| c.is_ascii_digit())
                .len();
        if digits == 0 {
            return None;
        }
        rest = &frac[digits..];
    }
    let offset_secs = if rest.is_empty()
        || rest.eq_ignore_ascii_case("z") {
        0
    } else {
        let (sign, digits) = match rest.as_bytes()[0] {
            b'+' => (1i64, &rest[1..]),
            b'-' => (-1i64, &rest[1..]),
            _ => return None,
        };
        let digits: String = digits.chars()
            .filter(|c| *c != ':').collect();
        if digits.len() != 4
            || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let oh: i64 = digits[..2].parse().ok()?;
        let om: i64 = digits[2..].parse().ok()?;
        if oh > 23 || om > 59 {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    };
    Some(days_from_civil(year, month, day) * 86_400
        + hour * 3600 + minute * 60 + second - offset_secs)
}

fn fresh_age(now: i64, then: i64, max_age: i64) -> Option<i64> {
    let age = now - then;
    if (-LR_FUTURE_SKEW_SECS..=max_age).contains(&age) {
        Some(age.max(0))
    } else {
        None
    }
}

fn normalize_app_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_this_app(app: &serde_json::Value) -> bool {
    ["id", "label"].iter().any(|key| {
        app[key].as_str()
            .map(|s| normalize_app_key(s)
                .contains("masteringreality"))
            .unwrap_or(false)
    })
}

/// Pure deferral decision over a parsed state.json.
/// Some only when the state is fresh, the catalog is
/// fresh with no stale reason, and this app is published
/// current or owed (with an installed version matching
/// this copy, when one is published). Every other shape
/// — absent fields, stale, unknown, another app — is
/// None and the standalone check runs unchanged.
pub fn lr_deferral_decision(state: &serde_json::Value,
                            current_version: &str,
                            now: i64) -> Option<LrDeferral> {
    let generated_age = fresh_age(
        now, parse_epoch_value(&state["generated_at"])?,
        LR_GENERATED_MAX_AGE_SECS)?;
    let catalog = &state["catalog"];
    if !catalog.is_object() {
        return None;
    }
    match &catalog["stale_reason"] {
        serde_json::Value::Null => {}
        serde_json::Value::String(s) if s.trim().is_empty() => {}
        _ => return None,
    }
    let catalog_age = fresh_age(
        now, parse_epoch_value(&catalog["last_success_at"])?,
        LR_CATALOG_MAX_AGE_SECS)?;
    let app = state["apps"].as_array()?
        .iter().find(|a| is_this_app(a))?;
    let update_state = app["update_state"].as_str()?
        .trim().to_ascii_lowercase();
    if update_state != "current" && update_state != "owed" {
        return None;
    }
    if let Some(installed) = app["installed_version"].as_str()
        .map(str::trim).filter(|s| !s.is_empty()) {
        let installed = installed.strip_prefix('v')
            .unwrap_or(installed);
        if installed != current_version {
            // The catalog entry is for a different copy;
            // it says nothing authoritative about this one.
            return None;
        }
    }
    Some(LrDeferral {
        update_state,
        latest_version: app["latest_version"].as_str()
            .map(str::trim).filter(|s| !s.is_empty())
            .map(|s| s.strip_prefix('v').unwrap_or(s).to_string()),
        generated_age_secs: generated_age,
        catalog_age_secs: catalog_age,
    })
}

/// The current Launching Reality deferral for this copy,
/// if a fresh authoritative state is published. A missing
/// or unreadable file is simply no deferral.
pub fn lr_deferral(current_version: &str) -> Option<LrDeferral> {
    let path = lr_state_path();
    log_lr_selection(&path);
    let text = std::fs::read_to_string(&path).ok()?;
    let state: serde_json::Value =
        serde_json::from_str(&text).ok()?;
    lr_deferral_decision(&state, current_version, unix_now())
}

/// Log the chosen LR state source + age on selection
/// change only (source/path/age-bucket), warning when
/// absent or stale (>3600s) with the reason. No spam.
fn log_lr_selection(path: &std::path::Path) {
    use std::sync::Mutex;
    static LAST: Mutex<Option<String>> = Mutex::new(None);
    let age = std::fs::metadata(path)
        .and_then(|m| m.modified()).ok()
        .and_then(|t| std::time::SystemTime::now()
            .duration_since(t).ok())
        .map(|d| d.as_secs());
    let bucket = match age {
        None => "absent",
        Some(a) if a <= 20 * 60 => "fresh",
        Some(a) if a <= 3600 => "aging",
        Some(_) => "stale",
    };
    let source = crate::diag::app_dir_source(path);
    let key = format!("{}|{source}|{bucket}", path.display());
    let changed = LAST.lock().map(|mut last| {
        let changed = last.as_deref() != Some(key.as_str());
        if changed { *last = Some(key); }
        changed
    }).unwrap_or(false);
    if !changed { return; }
    crate::diag::log_line(format!(
        "lr-state selection source={source} path={} state_age={} bucket={bucket} purpose=update-deferral{}",
        path.display(),
        age.map(|a| format!("{a}s"))
            .unwrap_or_else(|| "absent".into()),
        match bucket {
            "absent" => " stale_reason=no state.json in the chosen base; standalone check runs (macOS never falls back to ~/Documents)",
            "stale" => " stale_reason=state.json older than 3600s; LR heartbeat/catalog not refreshing it",
            _ => "",
        }));
}

/// SHA-256 (FIPS 180-4), implemented here so installer
/// verification needs no extra dependency. Tested against the
/// standard vectors below.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5,
        0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
        0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
        0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
        0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
        0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(
                [block[i * 4], block[i * 4 + 1],
                 block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18)
                ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19)
                ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0)
                .wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11)
                ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch)
                .wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13)
                ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e;
            e = d.wrapping_add(t1);
            d = c; c = b; b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// The SHA-256 digest automatic install requires, fail-closed:
/// an empty, non-sha256, or malformed digest refuses the
/// automatic install and points at Manual instead of silently
/// skipping verification.
pub fn required_sha256(info: &ReleaseInfo) -> Result<String, String> {
    let expected = info.digest.strip_prefix("sha256:")
        .map(|d| d.to_ascii_lowercase())
        .filter(|d| d.len() == 64
            && d.bytes().all(|b| b.is_ascii_hexdigit()));
    expected.ok_or_else(|| format!(
        "the release asset has no SHA-256 digest, so automatic \
         install is refused; use Manual to download it yourself: {}",
        info.html_url))
}

/// Verify a downloaded installer before it is ever run: exact
/// size from the release asset, PE magic, and the SHA-256 digest
/// GitHub reports for the asset. The digest is required — no
/// digest, no automatic install (see `required_sha256`).
pub fn verify_installer_bytes(info: &ReleaseInfo,
                              bytes: &[u8]) -> Result<(), String> {
    let expected = required_sha256(info)?;
    let magic_ok = if info.installer_name.ends_with(".dmg") {
        // A DMG ends with a 512-byte "koly" trailer block.
        bytes.len() >= 512
            && &bytes[bytes.len() - 512..bytes.len() - 508] == b"koly"
    } else {
        bytes.len() >= 2 && &bytes[0..2] == b"MZ"
    };
    if bytes.len() < 100_000 || !magic_ok {
        return Err("downloaded installer looks invalid".into());
    }
    if info.size > 0 && bytes.len() as u64 != info.size {
        return Err(format!(
            "downloaded installer size mismatch (expected {} bytes, got {})",
            info.size, bytes.len()));
    }
    if sha256_hex(bytes) != expected {
        return Err(
            "downloaded installer failed SHA-256 verification".into());
    }
    Ok(())
}

/// Where downloaded installers and the update helper live:
/// %LOCALAPPDATA%\MasteringReality\UpdateCache on Windows
/// (state_dir/UpdateCache elsewhere), always under their real
/// release/helper names. Never %TEMP%, never a hash- or
/// pid-named exe: Defender heuristics flag executables
/// spawned from temp under generated names.
pub fn update_cache_dir() -> PathBuf {
    state_dir().join("UpdateCache")
}

pub const HELPER_NAME: &str = "MasteringRealityUpdateHelper.exe";

/// Sanitized cache label for log lines (no profile path).
pub fn cache_label(path: &Path) -> String {
    // Split on both separators so a Windows path labels
    // correctly even when logged from another platform.
    let text = path.to_string_lossy();
    let name = text.rsplit(['\\', '/']).next().unwrap_or("");
    format!("UpdateCache/{name}")
}

/// One bounded delta attempt (standalone only; the caller
/// enforced that). Ok = reconstructed installer bytes,
/// already hash-verified; Err = fallback reason.
fn try_delta_download(
    agent: &ureq::Agent,
    info: &ReleaseInfo,
) -> Result<Vec<u8>, String> {
    require_standalone()?;
    let (base, asset_name) = info.installer_url
        .rsplit_once('/')
        .ok_or("installer URL has no asset name")?;
    if asset_name != info.installer_name {
        return Err("installer URL asset name mismatch".into());
    }
    let full_sha = required_sha256(info)?;
    let fetch = |url: &str, limit: u64| -> Result<Vec<u8>, String> {
        let resp = agent.get(url)
            .set("User-Agent", "MasteringReality")
            .call()
            .map_err(|e| match e {
                ureq::Error::Status(code, _) =>
                    format!("HTTP {code}"),
                other => format!("transport error: {other}"),
            })?;
        let mut bytes = Vec::new();
        use std::io::Read;
        resp.into_reader().take(limit + 1).read_to_end(&mut bytes)
            .map_err(|e| format!("read failed: {e}"))?;
        if bytes.len() as u64 > limit {
            return Err("response over its size cap".into());
        }
        Ok(bytes)
    };
    let manifest_bytes = fetch(
        &format!("{base}/delta-manifest.json"), 1024 * 1024)
        .map_err(|e| format!("manifest fetch: {e}"))?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&manifest_bytes)
            .map_err(|_| "manifest is not valid JSON".to_string())?;
    let platform = if cfg!(target_os = "macos") {
        "macos"
    } else {
        "windows"
    };
    let cache = update_cache_dir();
    let _ = std::fs::create_dir_all(&cache);
    let plan = crate::delta::plan(
        &manifest, "masteringreality", &info.version, platform,
        asset_name, &full_sha, info.size, &cache,
        "MasteringReality-")?;
    let delta_bytes = fetch(
        &format!("{base}/{}", plan.delta_asset), plan.delta_size)
        .map_err(|e| format!("delta fetch: {e}"))?;
    let from_bytes = std::fs::read(&plan.from_path)
        .map_err(|e| format!("cached installer unreadable: {e}"))?;
    let bytes = crate::delta::reconstruct(
        &from_bytes, &delta_bytes, &plan, &full_sha, info.size)?;
    crate::diag::log_line(format!(
        "delta: path=delta asset={asset_name} delta_bytes={} \
         full_bytes={} saved_bytes={} from_sha256={}",
        plan.delta_size, info.size,
        info.size.saturating_sub(plan.delta_size),
        &plan.from_sha256[..12]));
    Ok(bytes)
}

/// Download the installer to the update cache and verify it.
/// Nothing is launched from here.
pub fn download_installer(info: &ReleaseInfo) -> Result<PathBuf, String> {
    require_standalone()?;
    // Fail closed before downloading anything unverifiable.
    required_sha256(info)?;
    if info.installer_name.contains('/')
        || info.installer_name.contains('\\') {
        return Err("installer asset name is not a plain filename".into());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(120))
        .build();
    // Delta first (patched 2026-12-31), standalone only:
    // download_installer already refused non-standalone
    // above, so the VST3 in a DAW never reaches this. Any
    // delta failure falls back to the full download, and
    // reconstructed bytes pass the same verify gate.
    let bytes = match try_delta_download(&agent, info) {
        Ok(bytes) => bytes,
        Err(reason) => {
            crate::diag::log_line(format!(
                "delta: path=full fallback_reason={}",
                reason.chars().take(160).collect::<String>()));
            let resp = agent.get(&info.installer_url)
                .set("User-Agent", "MasteringReality")
                .call()
                .map_err(|e| match e {
                    ureq::Error::Status(code, _) =>
                        format!("update download HTTP {code}"),
                    other => format!(
                        "update download transport error: {other}"),
                })?;
            crate::diag::log_update_preflight(
                &update_cache_dir(), info.size, resp.header("date"));
            crate::diag::set_update_status(&format!(
                "downloading update v{}", info.version));
            let limit = if info.size > 0 {
                info.size + 1
            } else {
                200_000_000
            };
            let mut bytes = Vec::new();
            use std::io::Read;
            resp.into_reader().take(limit).read_to_end(&mut bytes)
                .map_err(|e| format!(
                    "update download read failed [{}]: {e}",
                    crate::diag::io_error_code(&e)))?;
            bytes
        }
    };
    verify_installer_bytes(info, &bytes)?;
    let cache = update_cache_dir();
    std::fs::create_dir_all(&cache).map_err(|e| format!(
        "update cache could not be created [{}]: {e}",
        crate::diag::io_error_code(&e)))?;
    let path = cache.join(&info.installer_name);
    let part = cache.join(format!("{}.part", info.installer_name));
    crate::diag::log_line(format!(
        "update cache: installer staged as {} ({} bytes)",
        cache_label(&path), bytes.len()));
    std::fs::write(&part, &bytes)
        .map_err(|e| format!("update staging write failed [{}]: {e}",
            crate::diag::io_error_code(&e)))?;
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&part, &path)
        .map_err(|e| format!("update staging rename failed [{}]: {e}",
            crate::diag::io_error_code(&e)))?;
    Ok(path)
}


/// Copy the shipped helper exe into the update cache under
/// its real name and spawn it with a job JSON. The helper
/// (GUI subsystem, VERSIONINFO + icon) replaces the old
/// hidden the old script host scripts. A missing helper is logged as
/// Defender-relevant (quarantine-suspected) and the caller
/// falls back to the manual installer path.
#[cfg(windows)]
fn spawn_update_helper(job: serde_json::Value, context: &str)
    -> Result<u32, String>
{
    let cache = update_cache_dir();
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let installed = relaunch_path().parent()
        .map(|d| d.join(HELPER_NAME))
        .unwrap_or_else(|| PathBuf::from(HELPER_NAME));
    let beside_me = std::env::current_exe().ok()
        .and_then(|e| e.parent().map(|d| d.join(HELPER_NAME)));
    let source = [Some(installed), beside_me].into_iter().flatten()
        .find(|p| p.is_file());
    let cached = cache.join(HELPER_NAME);
    match source {
        Some(src) => {
            if std::fs::copy(&src, &cached).is_err()
                && !cached.is_file()
            {
                return Err(
                    "update helper could not be staged in the \
                     update cache".into());
            }
        }
        None if cached.is_file() => {
            crate::diag::log_line(
                "defender-relevant: installed update helper \
                 missing (quarantine-suspected); using the \
                 cached copy".into());
        }
        None => {
            crate::diag::error(
                "defender-relevant: update helper exe missing \
                 (quarantine-suspected if it was installed); \
                 automatic install unavailable, use Manual"
                    .into());
            let _ = crate::diag::export_to_downloads(
                env!("CARGO_PKG_VERSION"),
                "update helper exe missing (quarantine-suspected)");
            return Err(
                "update helper is missing; download the \
                 installer manually".into());
        }
    }
    let job_path = cache.join("update-job.json");
    std::fs::write(&job_path, job.to_string())
        .map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&cached);
    cmd.arg(&job_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::diag::hide_console(&mut cmd);
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_0008);
    }
    let child = cmd.spawn().map_err(|e| format!(
        "could not start the update helper: {e} [{}]",
        crate::diag::classify_os_error(
            e.raw_os_error().unwrap_or(-1))))?;
    crate::diag::log_spawn(context, HELPER_NAME,
        &[cache_label(&job_path)],
        "CREATE_NO_WINDOW|DETACHED_PROCESS", Some(child.id()));
    crate::diag::log_line(format!(
        "update cache: helper {} job {}",
        cache_label(&cached), cache_label(&job_path)));
    Ok(child.id())
}

/// Read one registry string value through advapi32 directly.
/// No reg.exe child: spawning reg.exe to read/write Run keys
/// and shell verbs is a classic Defender trojan heuristic,
/// and this app has no autostart to register anyway.
#[cfg(windows)]
fn registry_read(hive: usize, subkey: &str, name: &str)
    -> Option<String>
{
    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            key: *mut std::ffi::c_void,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            ty: *mut u32,
            data: *mut std::ffi::c_void,
            len: *mut u32,
        ) -> i32;
    }
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let sub = wide(subkey);
    let val = wide(name);
    // RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND
    let flags = 0x0002 | 0x0004 | 0x1000_0000;
    unsafe {
        let mut len: u32 = 0;
        let rc = RegGetValueW(
            hive as *mut std::ffi::c_void, sub.as_ptr(),
            val.as_ptr(), flags, std::ptr::null_mut(),
            std::ptr::null_mut(), &mut len);
        if rc != 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u16; (len as usize) / 2 + 1];
        let mut len2 = (buf.len() * 2) as u32;
        let rc = RegGetValueW(
            hive as *mut std::ffi::c_void, sub.as_ptr(),
            val.as_ptr(), flags, std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut std::ffi::c_void, &mut len2);
        if rc != 0 {
            return None;
        }
        let text = String::from_utf16_lossy(&buf);
        let text = text.trim_end_matches('\0').trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(expand_env(&text))
        }
    }
}

const HKLM: usize = 0x8000_0002;
const HKCU: usize = 0x8000_0001;

fn registry_install_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        return registry_read(
            HKLM, r"Software\\MasteringReality", "InstallDir")
            .map(PathBuf::from);
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// What to reopen after installing: the installed standalone
/// (the installer updates the registry InstallDir, which may
/// differ from a portable copy being run), else this executable.
pub fn relaunch_path() -> PathBuf {
    if let Some(dir) = registry_install_dir() {
        return dir.join("MasteringReality.exe");
    }
    std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from("MasteringReality.exe"))
}

/// This app's bundle on macOS (…/Mastering Reality.app),
/// derived from the running executable inside it. None for
/// a bare dev binary — auto-update then falls back to Manual.
pub fn app_bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // <app>.app / Contents / MacOS / <exe>
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    if macos.file_name()?.to_str()? != "MacOS"
        || contents.file_name()?.to_str()? != "Contents"
        || !app.file_name()?.to_str()?.ends_with(".app")
    {
        return None;
    }
    Some(app.to_path_buf())
}

/// Where the Mac VST3 lives: the per-user plug-in folder
/// every VST3 host scans (Ableton, REAPER, Cubase, FL
/// Studio, Studio One, Bitwig, …). Logic is not a VST3
/// host — it needs AU, which this build does not ship.
pub fn mac_vst3_dest() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join("Library/Audio/Plug-Ins/VST3/MasteringReality.vst3")
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// macOS install helper (beta): wait for the standalone to
/// exit, mount the verified DMG download, copy the bundles
/// out, detach, strip quarantine, ad-hoc sign, swap the app bundle and the VST3 bundle
/// (rename-based, so a DAW that has the old VST3 loaded
/// keeps its loaded image and picks the new one up on
/// rescan/restart — the file is never overwritten under
/// it), record the installed fingerprint, relaunch. Any
/// failure leaves a note + a day's backoff and relaunches
/// the old app.
pub fn mac_install_script(
    dmg: &Path,
    app_dest: &Path,
    vst3_dest: &Path,
    dir: &Path,
    fingerprint: &str,
    pid: u32,
    release_url: &str,
) -> String {
    const TEMPLATE: &str = r#"#!/bin/sh
DMG=__DMG__
APP_DEST=__APP_DEST__
VST3_DEST=__VST3_DEST__
STATE=__STATE__
FP=__FP__
URL=__URL__
PID=__PID__
STAGING="$(dirname "$DMG")/mastering-reality-update-$$"
MNT="$STAGING/mnt"
MOUNTED=0
detach() {
  if [ "$MOUNTED" = 1 ]; then
    hdiutil detach "$MNT" -quiet 2>/dev/null || hdiutil detach "$MNT" -force -quiet 2>/dev/null
    MOUNTED=0
  fi
}
mkdir -p "$STATE"
exec >>"$STATE/update-helper.log" 2>&1
echo "$(date '+%Y-%m-%d %H:%M:%S') helper start: app=Mastering Reality context=update-helper exe=sh pid=$$ flags=n/a parent_pid=$PID args=[$0]"
echo "helper: waiting for pid $PID"
i=0
while kill -0 "$PID" 2>/dev/null; do
  i=$((i+1))
  if [ "$i" -gt 1200 ]; then echo "helper: app did not quit in 120s"; exit 1; fi
  sleep 0.1
done
fail() {
  echo "helper: $1"
  printf 'Automatic update did not finish: %s Download it manually: %s' "$1" "$URL" > "$STATE/update-failure.txt"
  printf '%s\n%s' "$FP" "$(( $(date +%s) + 86400 ))" > "$STATE/update-backoff.txt"
  detach
  rm -rf "$STAGING"
  if [ ! -d "$APP_DEST" ] && [ -d "$APP_DEST.old" ]; then mv "$APP_DEST.old" "$APP_DEST"; fi
  if [ -d "$APP_DEST" ]; then open "$APP_DEST"; fi
  echo "$(date '+%Y-%m-%d %H:%M:%S') helper exit: app=Mastering Reality context=update-helper exe=sh pid=$$ exit_code=1"
  exit 1
}
rm -rf "$STAGING"
mkdir -p "$MNT" || fail "could not create the staging folder."
hdiutil attach -nobrowse -readonly -mountpoint "$MNT" "$DMG" >/dev/null || fail "the download could not be mounted."
MOUNTED=1
[ -x "$MNT/Mastering Reality.app/Contents/MacOS/MasteringReality" ] || fail "the download is missing the app."
[ -d "$MNT/MasteringReality.vst3/Contents/MacOS" ] || fail "the download is missing the VST3."
ditto "$MNT/Mastering Reality.app" "$STAGING/Mastering Reality.app" || fail "the app could not be copied out of the download."
ditto "$MNT/MasteringReality.vst3" "$STAGING/MasteringReality.vst3" || fail "the VST3 could not be copied out of the download."
detach
APP_SRC="$STAGING/Mastering Reality.app"
VST3_SRC="$STAGING/MasteringReality.vst3"
xattr -dr com.apple.quarantine "$APP_SRC" "$VST3_SRC" 2>/dev/null
codesign --force --deep --sign - "$APP_SRC" 2>/dev/null
codesign --force --deep --sign - "$VST3_SRC" 2>/dev/null
swap() {
  rm -rf "$2.old"
  if [ -e "$2" ]; then mv "$2" "$2.old" || return 1; fi
  if ! mv "$1" "$2"; then
    if [ -e "$2.old" ]; then mv "$2.old" "$2"; fi
    return 1
  fi
  rm -rf "$2.old"
}
swap "$APP_SRC" "$APP_DEST" || fail "the app could not be replaced (check it is in a folder you can write to, like Applications)."
mkdir -p "$(dirname "$VST3_DEST")" || fail "the VST3 folder could not be created."
swap "$VST3_SRC" "$VST3_DEST" || fail "the VST3 could not be replaced."
printf '%s' "$FP" > "$STATE/installed-fingerprint.txt"
rm -f "$STATE/pending-fingerprint.txt" "$STATE/staged-update.txt" "$STATE/update-backoff.txt" "$STATE/rolled-back-fingerprint.txt" "$STATE/update-failure.txt"
rm -rf "$STAGING" "$DMG"
echo "helper: update installed and relaunched"
open "$APP_DEST"
echo "$(date '+%Y-%m-%d %H:%M:%S') helper exit: app=Mastering Reality context=update-helper exe=sh pid=$$ exit_code=0"
exit 0
"#;
    TEMPLATE
        .replace("__DMG__", &sh_quote(&dmg.to_string_lossy()))
        .replace("__APP_DEST__", &sh_quote(&app_dest.to_string_lossy()))
        .replace("__VST3_DEST__", &sh_quote(&vst3_dest.to_string_lossy()))
        .replace("__STATE__", &sh_quote(&dir.to_string_lossy()))
        .replace("__FP__", &sh_quote(fingerprint))
        .replace("__URL__", &sh_quote(release_url))
        .replace("__PID__", &pid.to_string())
}

/// macOS crash-on-first-launch rollback helper: restore the
/// backed-up app + VST3 bundles (rename-based, same as the
/// install swap), record the restored fingerprint, relaunch.
/// The rolled-back suppression record stays in place.
pub fn mac_rollback_script(
    marker: &FirstLaunchMarker,
    dir: &Path,
    pid: u32,
) -> String {
    const TEMPLATE: &str = r#"#!/bin/sh
BACKUP=__BACKUP__
APP_DEST=__APP_DEST__
VST3_DEST=__VST3_DEST__
STATE=__STATE__
RESTORED_FP=__RESTORED_FP__
URL=__URL__
PID=__PID__
mkdir -p "$STATE"
exec >>"$STATE/update-helper.log" 2>&1
echo "$(date '+%Y-%m-%d %H:%M:%S') helper start: app=Mastering Reality context=rollback-helper exe=sh pid=$$ flags=n/a parent_pid=$PID args=[$0]"
echo "rollback: waiting for pid $PID"
i=0
while kill -0 "$PID" 2>/dev/null; do
  i=$((i+1))
  if [ "$i" -gt 1200 ]; then echo "rollback: app did not quit in 120s"; exit 1; fi
  sleep 0.1
done
fail() {
  echo "rollback: $1"
  printf 'The new build crashed on its first launch and the rollback did not finish: %s Download it manually: %s' "$1" "$URL" > "$STATE/update-failure.txt"
  if [ ! -d "$APP_DEST" ] && [ -d "$APP_DEST.old" ]; then mv "$APP_DEST.old" "$APP_DEST"; fi
  if [ -d "$APP_DEST" ]; then open "$APP_DEST"; fi
  echo "$(date '+%Y-%m-%d %H:%M:%S') helper exit: app=Mastering Reality context=rollback-helper exe=sh pid=$$ exit_code=1"
  exit 1
}
swap() {
  rm -rf "$2.old"
  if [ -e "$2" ]; then mv "$2" "$2.old" || return 1; fi
  if ! mv "$1" "$2"; then
    if [ -e "$2.old" ]; then mv "$2.old" "$2"; fi
    return 1
  fi
  rm -rf "$2.old"
}
[ -x "$BACKUP/Mastering Reality.app/Contents/MacOS/MasteringReality" ] || fail "the rollback copy is missing."
swap "$BACKUP/Mastering Reality.app" "$APP_DEST" || fail "the app could not be restored."
if [ -d "$BACKUP/MasteringReality.vst3" ]; then
  mkdir -p "$(dirname "$VST3_DEST")"
  swap "$BACKUP/MasteringReality.vst3" "$VST3_DEST" || fail "the VST3 could not be restored."
else
  rm -rf "$VST3_DEST"
fi
xattr -dr com.apple.quarantine "$APP_DEST" "$VST3_DEST" 2>/dev/null
codesign --force --deep --sign - "$APP_DEST" 2>/dev/null
if [ -d "$VST3_DEST" ]; then codesign --force --deep --sign - "$VST3_DEST" 2>/dev/null; fi
if [ -n "$RESTORED_FP" ]; then
  printf '%s' "$RESTORED_FP" > "$STATE/installed-fingerprint.txt"
else
  rm -f "$STATE/installed-fingerprint.txt"
fi
rm -f "$STATE/pending-fingerprint.txt" "$STATE/staged-update.txt"
rm -rf "$BACKUP"
echo "rollback: old build restored and relaunched"
open "$APP_DEST"
echo "$(date '+%Y-%m-%d %H:%M:%S') helper exit: app=Mastering Reality context=rollback-helper exe=sh pid=$$ exit_code=0"
exit 0
"#;
    TEMPLATE
        .replace("__BACKUP__", &sh_quote(&marker.rollback_installer))
        .replace("__APP_DEST__", &sh_quote(&marker.rollback_standalone_dest))
        .replace("__VST3_DEST__", &sh_quote(&marker.rollback_vst3_dest))
        .replace("__STATE__", &sh_quote(&dir.to_string_lossy()))
        .replace("__RESTORED_FP__", &sh_quote(&marker.rollback_fingerprint))
        .replace("__URL__", &sh_quote(&marker.rollback_url))
        .replace("__PID__", &pid.to_string())
}

/// Hand a downloaded+verified installer to the silent helper.
/// The caller exits the process right after this returns Ok;
/// the helper waits for that exit, installs silently/elevated
/// (standalone and VST3 together), records the fingerprint on
/// success, and relaunches. On Err nothing was launched.
fn install_downloaded(info: &ReleaseInfo, installer: &Path)
    -> Result<(), String> {
    require_standalone()?;
    #[cfg(target_os = "macos")]
    {
        let dir = state_dir();
        let app_dest = app_bundle_path().ok_or_else(|| format!(
            "Automatic install needs the app bundle. \
             Download it manually: {}", info.html_url))?;
        record_pending_in(&dir, info)?;
        let script = mac_install_script(
            installer, &app_dest, &mac_vst3_dest(), &dir,
            &info.fingerprint(), std::process::id(),
            &info.html_url);
        let script_path = std::env::temp_dir()
            .join(format!("MasteringReality-update-{}.sh", info.version));
        std::fs::write(&script_path, script).map_err(|e| e.to_string())?;
        let child = std::process::Command::new("/bin/sh")
            .arg(&script_path)
            .spawn()
            .map_err(|e| format!("could not start the update helper: {e}"))?;
        crate::diag::log_spawn("update-helper", "/bin/sh",
            &[script_path.to_string_lossy().into_owned()],
            crate::diag::spawn_flags(), Some(child.id()));
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = installer;
        Err(format!(
            "Automatic install is not available on this platform. \
             Download it manually: {}", info.html_url))
    }
    #[cfg(windows)]
    {
        let dir = state_dir();
        record_pending_in(&dir, info)?;
        let job = serde_json::json!({
            "mode": "update",
            "pid": std::process::id(),
            "installer": installer.to_string_lossy(),
            "relaunch": relaunch_path().to_string_lossy(),
            "state_dir": dir.to_string_lossy(),
            "fingerprint": info.fingerprint(),
            "release_url": info.html_url,
            "log": dir.join("update-helper.log")
                .to_string_lossy(),
        });
        spawn_update_helper(job, "update-helper")?;
        Ok(())
    }
}

/// Update now / Reinstall / automatic install: download +
/// verify the installer, then hand off to the helper (caller
/// exits after Ok). A staged copy of the same release is
/// reused instead of downloading again.
pub fn install_update(info: &ReleaseInfo) -> Result<(), String> {
    require_standalone()?;
    // Keep a verified rollback copy of this version and arm
    // the first-launch guard before anything is swapped.
    prepare_rollback(env!("CARGO_PKG_VERSION"), info);
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        return Err(format!(
            "Automatic install is not available on this platform. \
             Download it manually: {}", info.html_url));
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(staged) = staged_installer(info) {
        return install_staged(info, &staged);
    }
    let installer = download_installer(info)?;
    install_downloaded(info, &installer)
}

/// Install a previously staged installer: re-verify its bytes
/// against the release size + SHA-256 digest first, so what
/// runs is exactly what was verified when it was staged.
pub fn install_staged(info: &ReleaseInfo, installer: &Path)
    -> Result<(), String> {
    require_standalone()?;
    // No download here: free disk + last known clock skew
    // before the staged installer runs.
    crate::diag::log_update_preflight(
        installer.parent().unwrap_or(&update_cache_dir()),
        info.size, None);
    crate::diag::set_update_status(&format!(
        "installing staged update v{}", info.version));
    let bytes = std::fs::read(installer).map_err(|e| format!(
        "staged installer could not be read ({e}); \
         use Manual to download it yourself: {}", info.html_url))?;
    verify_installer_bytes(info, &bytes)?;
    install_downloaded(info, installer)
}


// ---- Deferred restart, changelog, rollback ----

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Weekday for a day count since the epoch: 0 = Sunday
/// (1970-01-01 was a Thursday).
fn weekday_from_days(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

fn nth_sunday(year: i64, month: i64, n: i64) -> i64 {
    let first = days_from_civil(year, month, 1);
    let offset = (7 - weekday_from_days(first)) % 7;
    1 + offset + (n - 1) * 7
}

/// US Eastern offset in hours for a Unix timestamp: EDT (-4)
/// from the second Sunday of March 07:00 UTC to the first
/// Sunday of November 06:00 UTC, EST (-5) otherwise.
pub fn eastern_offset_hours(unix: i64) -> i64 {
    let (year, _, _) = civil_from_days(unix.div_euclid(86_400));
    let dst_start = days_from_civil(year, 3, nth_sunday(year, 3, 2))
        * 86_400 + 7 * 3600;
    let dst_end = days_from_civil(year, 11, nth_sunday(year, 11, 1))
        * 86_400 + 6 * 3600;
    if unix >= dst_start && unix < dst_end { -4 } else { -5 }
}

/// Eastern (weekday 0=Sunday, hour, minute) for a timestamp.
pub fn eastern_parts(unix: i64) -> (i64, i64, i64) {
    let local = unix + eastern_offset_hours(unix) * 3600;
    let days = local.div_euclid(86_400);
    let tod = local.rem_euclid(86_400);
    (weekday_from_days(days), tod / 3600, (tod % 3600) / 60)
}

pub fn format_eastern_hm(unix: i64) -> String {
    let (_, h, m) = eastern_parts(unix);
    format!("{h:02}:{m:02} ET")
}

/// A foreground window covering the whole screen (a game or
/// DAW in fullscreen) defers the automatic restart so the
/// UAC prompt never steals focus mid-session.
pub fn covers_screen(rect: (i32, i32, i32, i32),
                     screen: (i32, i32)) -> bool {
    rect.0 <= 0 && rect.1 <= 0
        && rect.2 >= screen.0 && rect.3 >= screen.1
}

#[cfg(windows)]
pub fn fullscreen_other_app() -> bool {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
    extern "system" {
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn GetClassNameW(hwnd: Hwnd, name: *mut u16, max: i32) -> i32;
    }
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == std::process::id() {
            return false;
        }
        // The desktop shell covers the screen by definition;
        // it is not a fullscreen app.
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), 64);
        if len > 0 {
            let class = String::from_utf16_lossy(
                &class[..len as usize]);
            if matches!(class.as_str(),
                        "Progman" | "WorkerW" | "Shell_TrayWnd") {
                return false;
            }
        }
        let mut rect = Rect::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
        covers_screen(
            (rect.left, rect.top, rect.right, rect.bottom),
            (GetSystemMetrics(SM_CXSCREEN),
             GetSystemMetrics(SM_CYSCREEN)))
    }
}

/// macOS: another app's normal-layer window covering the
/// main display (fullscreen game/DAW) defers the automatic
/// restart, same rule as Windows. CoreGraphics window list
/// via FFI; any failure reads as not fullscreen.
#[cfg(target_os = "macos")]
pub fn fullscreen_other_app() -> bool {
    use std::ffi::{c_char, c_double, c_long, c_void};
    type CFRef = *const c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGPoint { x: c_double, y: c_double }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGSize { width: c_double, height: c_double }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGRect { origin: CGPoint, size: CGSize }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGWindowListCopyWindowInfo(
            option: u32, relative_to: u32) -> CFRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(array: CFRef) -> c_long;
        fn CFArrayGetValueAtIndex(array: CFRef, i: c_long) -> CFRef;
        fn CFDictionaryGetValue(dict: CFRef, key: CFRef) -> CFRef;
        fn CFNumberGetValue(
            number: CFRef, the_type: c_long, value: *mut c_void) -> u8;
        fn CFStringCreateWithCString(
            alloc: CFRef, cstr: *const c_char, encoding: u32) -> CFRef;
        fn CFRelease(cf: CFRef);
    }
    // kCGWindowListOptionOnScreenOnly | ExcludeDesktopElements
    const OPTIONS: u32 = (1 << 0) | (1 << 4);
    const K_CF_NUMBER_DOUBLE: c_long = 13;
    const K_CF_NUMBER_INT: c_long = 9;
    const UTF8: u32 = 0x0800_0100;
    unsafe {
        let screen = CGDisplayBounds(CGMainDisplayID());
        let list = CGWindowListCopyWindowInfo(OPTIONS, 0);
        if list.is_null() {
            return false;
        }
        let key = |name: &str| -> CFRef {
            let c = std::ffi::CString::new(name).unwrap();
            CFStringCreateWithCString(
                std::ptr::null(), c.as_ptr(), UTF8)
        };
        let (k_bounds, k_pid, k_layer) = (
            key("kCGWindowBounds"),
            key("kCGWindowOwnerPID"),
            key("kCGWindowLayer"),
        );
        let (k_x, k_y, k_w, k_h) = (
            key("X"), key("Y"), key("Width"), key("Height"));
        let num = |dict: CFRef, k: CFRef| -> Option<f64> {
            let v = CFDictionaryGetValue(dict, k);
            if v.is_null() {
                return None;
            }
            let mut out: c_double = 0.0;
            if CFNumberGetValue(
                v, K_CF_NUMBER_DOUBLE,
                &mut out as *mut c_double as *mut c_void) == 0
            {
                return None;
            }
            Some(out)
        };
        let int = |dict: CFRef, k: CFRef| -> Option<i64> {
            let v = CFDictionaryGetValue(dict, k);
            if v.is_null() {
                return None;
            }
            let mut out: i64 = 0;
            if CFNumberGetValue(
                v, K_CF_NUMBER_INT,
                &mut out as *mut i64 as *mut c_void) == 0
            {
                return None;
            }
            Some(out)
        };
        let mut found = false;
        let count = CFArrayGetCount(list);
        for i in 0..count {
            let win = CFArrayGetValueAtIndex(list, i);
            if win.is_null()
                || int(win, k_layer) != Some(0)
                || int(win, k_pid)
                    == Some(std::process::id() as i64)
            {
                continue;
            }
            let bounds = CFDictionaryGetValue(win, k_bounds);
            if bounds.is_null() {
                continue;
            }
            if let (Some(x), Some(y), Some(w), Some(h)) = (
                num(bounds, k_x), num(bounds, k_y),
                num(bounds, k_w), num(bounds, k_h),
            ) {
                // Window rect vs main display, in points.
                if x <= screen.origin.x + 1.0
                    && y <= screen.origin.y + 1.0
                    && x + w >= screen.origin.x
                        + screen.size.width - 1.0
                    && y + h >= screen.origin.y
                        + screen.size.height - 1.0
                {
                    found = true;
                    break;
                }
            }
        }
        for k in [k_bounds, k_pid, k_layer, k_x, k_y, k_w, k_h] {
            if !k.is_null() {
                CFRelease(k);
            }
        }
        CFRelease(list);
        found
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn fullscreen_other_app() -> bool {
    false
}

/// Why an automatic install is deferred, if it is. Pure so
/// the decision is unit-tested; the editor supplies the
/// live readings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeferReasons {
    pub audio: bool,
    pub fullscreen: bool,
}

impl DeferReasons {
    pub fn any(&self) -> bool {
        self.audio || self.fullscreen
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.audio { parts.push("audio is playing"); }
        if self.fullscreen { parts.push("another app is fullscreen"); }
        parts.join(", ")
    }
}

/// Changelog note after an update: Some(previous version)
/// when the stored last-seen version differs from this one.
/// A fresh install (nothing stored) gets no note.
pub fn changelog_due_in(dir: &Path, current: &str)
    -> Option<String> {
    let stored = read_trimmed(&dir.join(LAST_SEEN_FILE))?;
    if stored != current { Some(stored) } else { None }
}

pub fn record_last_seen_in(dir: &Path, current: &str) {
    let _ = write_state(dir, LAST_SEEN_FILE, current);
}

/// Opening the standalone: returns the previous version when
/// a changelog note is due, and records this version so the
/// note shows once. Dismissing is the editor's button.
pub fn take_changelog_note(current: &str) -> Option<String> {
    let dir = state_dir();
    let due = changelog_due_in(&dir, current);
    record_last_seen_in(&dir, current);
    due
}

pub fn open_changelog(version: &str) -> Result<(), String> {
    require_standalone()?;
    if version_parts(version).is_none() {
        return Err(format!("not a version: {version}"));
    }
    let url = format!(
        "https://github.com/{REPO}/releases/tag/v{version}");
    open_url(&url)
}

fn open_url(url: &str) -> Result<(), String> {
    crate::diag::open_browser(url)
}

// Rollback: before an update installs, a rollback copy of
// the current build is kept in the state dir and a
// first-launch marker is written. The reopened app clears
// the marker once its editor is up. If it crashes before
// that, the next launch rolls back (standalone + VST3
// together), logs it, and leaves a note. A failed
// download/verify never installs anything, so the current
// version simply keeps running: that is the verify-failure
// rollback.
//
// A version upgrade keeps the current version's verified
// installer (still downloadable from its own release). A
// same-version patch cannot: the patch replaced that
// release's asset, so re-downloading "the current version"
// would fetch the patched build itself. Same-version
// patches therefore keep copies of the installed standalone
// exe and VST3 file, restored by an elevated helper (the
// VST3 is staged for the pending-swap waiter when a DAW
// has it loaded, never swapped under the DAW).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirstLaunchMarker {
    pub target_version: String,
    pub attempts: u32,
    pub rollback_version: String,
    pub rollback_fingerprint: String,
    pub rollback_installer: String,
    pub rollback_url: String,
    /// Fingerprint of the build being installed, so a
    /// rollback can suppress auto-reinstalling that exact
    /// asset. Empty in markers written by older builds.
    pub target_fingerprint: String,
    /// "installer" (version upgrade; rollback_installer is
    /// the kept installer) or "files" (same-version patch;
    /// rollback_installer is the backup directory holding
    /// copies of the installed standalone + VST3).
    /// "installer" in markers written by older builds.
    pub rollback_kind: String,
    /// Files kind only: where the backed-up standalone exe
    /// goes back to.
    pub rollback_standalone_dest: String,
    /// Files kind only: where the backed-up VST3 goes back
    /// to (empty when no VST3 was installed to back up).
    pub rollback_vst3_dest: String,
}

pub fn write_first_launch_marker_in(dir: &Path,
                                    marker: &FirstLaunchMarker)
    -> Result<(), String> {
    write_state(dir, FIRST_LAUNCH_FILE, &format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        marker.target_version, marker.attempts,
        marker.rollback_version, marker.rollback_fingerprint,
        marker.rollback_installer, marker.rollback_url,
        marker.target_fingerprint, marker.rollback_kind,
        marker.rollback_standalone_dest,
        marker.rollback_vst3_dest))
}

pub fn read_first_launch_marker_in(dir: &Path)
    -> Option<FirstLaunchMarker> {
    let text = std::fs::read_to_string(
        dir.join(FIRST_LAUNCH_FILE)).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 6 {
        return None;
    }
    Some(FirstLaunchMarker {
        target_version: lines[0].trim().to_string(),
        attempts: lines[1].trim().parse().ok()?,
        rollback_version: lines[2].trim().to_string(),
        rollback_fingerprint: lines[3].trim().to_string(),
        rollback_installer: lines[4].trim().to_string(),
        rollback_url: lines[5].trim().to_string(),
        target_fingerprint: lines.get(6)
            .map(|l| l.trim().to_string()).unwrap_or_default(),
        rollback_kind: lines.get(7)
            .map(|l| l.trim().to_string())
            .filter(|k| !k.is_empty())
            .unwrap_or_else(|| "installer".to_string()),
        rollback_standalone_dest: lines.get(8)
            .map(|l| l.trim().to_string()).unwrap_or_default(),
        rollback_vst3_dest: lines.get(9)
            .map(|l| l.trim().to_string()).unwrap_or_default(),
    })
}

fn clear_marker_file(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FIRST_LAUNCH_FILE));
}

/// The editor is up: this launch survived, so the guard
/// stands down and the same-version file backup (if any)
/// has done its job. The guard itself uses clear_marker_file
/// so it never deletes the backup it is about to restore.
pub fn clear_first_launch_marker() {
    let dir = state_dir();
    clear_marker_file(&dir);
    let _ = std::fs::remove_dir_all(dir.join(ROLLBACK_FILES_DIR));
}

const ROLLBACK_FILES_DIR: &str = "rollback-files";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardDecision {
    /// No marker, or the install never landed (this is still
    /// the old version): clear and carry on.
    ClearAndContinue,
    /// First launch of the new version: count the attempt;
    /// the editor clears the marker once it is up.
    CountAttempt,
    /// The new version already had a launch that never
    /// reached the editor: roll back.
    Rollback,
}

/// Decide the guard from the marker, the running version,
/// and the recorded installed fingerprint. A same-version
/// patch keeps the version number, so version alone cannot
/// tell "patched build landed" from "install never landed,
/// old build relaunched": the install helper records the
/// target fingerprint on success, so only that proves the
/// patch landed. Without it the marker clears (the install
/// failure/backoff path owns that case) instead of counting
/// the old build's launch as the patch's first launch.
pub fn guard_decision(marker: &FirstLaunchMarker,
                      current: &str,
                      installed_fingerprint: Option<&str>)
    -> GuardDecision {
    if marker.target_version != current {
        return GuardDecision::ClearAndContinue;
    }
    if marker.rollback_version == marker.target_version {
        let landed = !marker.target_fingerprint.is_empty()
            && installed_fingerprint
                == Some(marker.target_fingerprint.as_str());
        if !landed {
            return GuardDecision::ClearAndContinue;
        }
    }
    if marker.attempts == 0 {
        GuardDecision::CountAttempt
    } else {
        GuardDecision::Rollback
    }
}

/// Where the installed VST3 file lives: the folder chosen
/// at install time (registry), else the standard Common
/// Files VST3 folder.
fn installed_vst3_path() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        return mac_vst3_dest();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let dir = registry_value("VST3Dir")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let pf = std::env::var("ProgramFiles")
                    .unwrap_or_else(|_| r"C:\Program Files".into());
                PathBuf::from(pf).join("Common Files").join("VST3")
            });
        dir.join("MasteringReality.vst3")
            .join("Contents").join("x86_64-win")
            .join("MasteringReality.vst3")
    }
}

fn copy_verified_pe(src: &Path, dest: &Path)
    -> Result<(), String> {
    let bytes = std::fs::read(src).map_err(|e| format!(
        "could not read {}: {e}", src.display()))?;
    if bytes.len() < 2 || &bytes[0..2] != b"MZ" {
        return Err(format!(
            "{} does not look like a Windows binary",
            src.display()));
    }
    std::fs::write(dest, &bytes).map_err(|e| format!(
        "could not write {}: {e}", dest.display()))?;
    let kept = std::fs::metadata(dest)
        .map_err(|e| e.to_string())?.len();
    if kept != bytes.len() as u64 {
        return Err(format!(
            "rollback copy of {} is incomplete",
            src.display()));
    }
    Ok(())
}

/// Same-version rollback copy: the installed standalone exe
/// and VST3 file, copied into state_dir/rollback-files and
/// verified (PE magic, exact size). The VST3 is optional —
/// a standalone-only install backs up just the exe — but
/// the standalone must copy cleanly or there is no guard.
pub fn backup_current_files_in(dir: &Path,
                               standalone_src: &Path,
                               vst3_src: Option<&Path>)
    -> Result<PathBuf, String> {
    let backup = dir.join(ROLLBACK_FILES_DIR);
    let _ = std::fs::remove_dir_all(&backup);
    std::fs::create_dir_all(&backup)
        .map_err(|e| e.to_string())?;
    copy_verified_pe(
        standalone_src, &backup.join("MasteringReality.exe"))?;
    if let Some(vst3) = vst3_src {
        copy_verified_pe(
            vst3, &backup.join("MasteringReality.vst3"))?;
    }
    Ok(backup)
}

fn copy_dir_all(src: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let to = dest.join(entry.file_name());
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// macOS rollback copy: the installed app bundle and VST3
/// bundle, copied into state_dir/rollback-files. Used for
/// every Mac update (version upgrade or same-version
/// patch), so the guard never depends on re-downloading an
/// asset a patch may have replaced.
pub fn backup_current_bundles_in(dir: &Path,
                                 app_src: &Path,
                                 vst3_src: Option<&Path>)
    -> Result<PathBuf, String> {
    let backup = dir.join(ROLLBACK_FILES_DIR);
    let _ = std::fs::remove_dir_all(&backup);
    std::fs::create_dir_all(&backup).map_err(|e| e.to_string())?;
    copy_dir_all(app_src, &backup.join("Mastering Reality.app"))?;
    if !backup.join("Mastering Reality.app/Contents/MacOS/MasteringReality")
        .is_file()
    {
        return Err("rollback copy of the app is incomplete".into());
    }
    if let Some(vst3) = vst3_src {
        copy_dir_all(vst3, &backup.join("MasteringReality.vst3"))?;
    }
    Ok(backup)
}

/// Keep a rollback copy of the current build and arm the
/// first-launch guard. Best effort: failure is logged and
/// the update proceeds without a rollback copy.
fn prepare_rollback(current: &str, target: &ReleaseInfo) {
    let result = (|| -> Result<FirstLaunchMarker, String> {
        let dir = state_dir();
        #[cfg(target_os = "macos")]
        {
            let app = app_bundle_path()
                .ok_or("not running from an app bundle")?;
            let vst3 = mac_vst3_dest();
            let vst3_src = if vst3.is_dir() {
                Some(vst3.as_path())
            } else {
                None
            };
            let backup = backup_current_bundles_in(
                &dir, &app, vst3_src)?;
            return Ok(FirstLaunchMarker {
                target_version: target.version.clone(),
                attempts: 0,
                rollback_version: current.to_string(),
                rollback_fingerprint:
                    read_trimmed(&dir.join(INSTALLED_FILE))
                        .unwrap_or_default(),
                rollback_installer:
                    backup.to_string_lossy().to_string(),
                rollback_url: target.html_url.clone(),
                target_fingerprint: target.fingerprint(),
                rollback_kind: "files".into(),
                rollback_standalone_dest:
                    app.to_string_lossy().to_string(),
                rollback_vst3_dest:
                    vst3.to_string_lossy().to_string(),
            });
        }
        if target.version == current {
            // Same-version patch: the release asset is the
            // patched build, so keep the installed files.
            let standalone = relaunch_path();
            let vst3 = installed_vst3_path();
            let vst3_src = if vst3.is_file() {
                Some(vst3.as_path())
            } else {
                None
            };
            let backup = backup_current_files_in(
                &dir, &standalone, vst3_src)?;
            return Ok(FirstLaunchMarker {
                target_version: target.version.clone(),
                attempts: 0,
                rollback_version: current.to_string(),
                // Baseline to restore after a rollback, so
                // patch detection compares against the build
                // actually restored.
                rollback_fingerprint:
                    read_trimmed(&dir.join(INSTALLED_FILE))
                        .unwrap_or_default(),
                rollback_installer:
                    backup.to_string_lossy().to_string(),
                rollback_url: target.html_url.clone(),
                target_fingerprint: target.fingerprint(),
                rollback_kind: "files".into(),
                rollback_standalone_dest:
                    standalone.to_string_lossy().to_string(),
                rollback_vst3_dest: if vst3_src.is_some() {
                    vst3.to_string_lossy().to_string()
                } else {
                    String::new()
                },
            });
        }
        let old = fetch_release_tag(current)?;
        let downloaded = download_installer(&old)?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let kept = dir.join(format!(
            "rollback-{}", old.installer_name));
        std::fs::copy(&downloaded, &kept)
            .map_err(|e| e.to_string())?;
        Ok(FirstLaunchMarker {
            target_version: target.version.clone(),
            attempts: 0,
            rollback_version: old.version.clone(),
            rollback_fingerprint: old.fingerprint(),
            rollback_installer: kept.to_string_lossy().to_string(),
            rollback_url: old.html_url.clone(),
            target_fingerprint: target.fingerprint(),
            rollback_kind: "installer".into(),
            rollback_standalone_dest: String::new(),
            rollback_vst3_dest: String::new(),
        })
    })();
    match result {
        Ok(marker) => {
            match write_first_launch_marker_in(&state_dir(), &marker) {
                Ok(()) => crate::diag::log_line(format!(
                    "update: rollback copy of v{current} kept; first-launch guard armed for v{}",
                    target.version)),
                Err(e) => crate::diag::error(format!(
                    "update: first-launch marker failed: {e}")),
            }
        }
        Err(e) => crate::diag::error(format!(
            "update: rollback copy unavailable ({e}); updating without it")),
    }
}

/// Launch the same-version files rollback. Returns true when
/// the helper was spawned and the caller must exit. The
/// backup is re-verified (present, PE magic) before anything
/// runs; a missing/corrupt standalone backup means no
/// rollback — the caller keeps running and logs it.
fn launch_files_rollback(marker: &FirstLaunchMarker,
                         dir: &Path) -> bool {
    if require_standalone().is_err() {
        return false;
    }
    let backup = PathBuf::from(&marker.rollback_installer);
    #[cfg(target_os = "macos")]
    {
        let exe = backup
            .join("Mastering Reality.app/Contents/MacOS/MasteringReality");
        if !exe.is_file() {
            crate::diag::error(format!(
                "update: rollback copy missing at {}; staying on the new build, use Manual: {}",
                exe.display(), marker.rollback_url));
            return false;
        }
        let script = mac_rollback_script(
            marker, dir, std::process::id());
        let script_path = std::env::temp_dir()
            .join("MasteringReality-rollback.sh");
        let launched = std::fs::write(&script_path, script)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                std::process::Command::new("/bin/sh")
                    .arg(&script_path)
                    .spawn()
                    .map(|child| crate::diag::log_spawn(
                        "rollback-helper", "/bin/sh",
                        &[script_path.to_string_lossy().into_owned()],
                        crate::diag::spawn_flags(), Some(child.id())))
                    .map_err(|e| e.to_string())
            });
        return match launched {
            Ok(()) => true,
            Err(e) => {
                crate::diag::error(format!(
                    "update: rollback helper failed to start ({e}); staying on the new build"));
                false
            }
        };
    }
    #[cfg(windows)]
    {
        let exe = backup.join("MasteringReality.exe");
        let verified = std::fs::read(&exe)
            .map(|b| b.len() > 100_000 && &b[0..2] == b"MZ")
            .unwrap_or(false);
        if !verified {
            crate::diag::error(format!(
                "update: rollback copy missing or invalid at {}; staying on the patched build, use Manual: {}",
                exe.display(), marker.rollback_url));
            return false;
        }
        if !marker.rollback_vst3_dest.is_empty()
            && !backup.join("MasteringReality.vst3").is_file()
        {
            crate::diag::error(
                "update: rollback VST3 copy missing; restoring the standalone only".into());
        }
        let job = serde_json::json!({
            "mode": "rollback",
            "pid": std::process::id(),
            "backup_dir": backup.to_string_lossy(),
            "standalone_dest": marker.rollback_standalone_dest,
            "vst3_dest": marker.rollback_vst3_dest,
            "state_dir": dir.to_string_lossy(),
            "restored_fingerprint": marker.rollback_fingerprint,
            "release_url": marker.rollback_url,
            "log": dir.join("update-helper.log")
                .to_string_lossy(),
        });
        return match spawn_update_helper(job, "rollback-helper") {
            Ok(_) => true,
            Err(e) => {
                crate::diag::error(format!(
                    "update: rollback helper failed to start ({e}); staying on the patched build"));
                false
            }
        };
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = backup;
        crate::diag::error(
            "update: files rollback is not available on this platform".into());
        false
    }
}

/// Standalone entry guard, run before the editor/audio start.
/// Returns true when a rollback install was launched and the
/// caller must exit so the helper can swap and relaunch.
pub fn first_launch_guard(current: &str) -> bool {
    if !is_standalone() {
        return false;
    }
    let dir = state_dir();
    let Some(marker) = read_first_launch_marker_in(&dir) else {
        return false;
    };
    let installed = read_trimmed(&dir.join(INSTALLED_FILE));
    match guard_decision(&marker, current, installed.as_deref()) {
        GuardDecision::ClearAndContinue => {
            clear_marker_file(&dir);
            false
        }
        GuardDecision::CountAttempt => {
            let mut marker = marker;
            marker.attempts = 1;
            let _ = write_first_launch_marker_in(&dir, &marker);
            crate::diag::log_line(format!(
                "update: first launch of v{current} after update from v{}",
                marker.rollback_version));
            false
        }
        GuardDecision::Rollback => {
            crate::diag::error(format!(
                "update: v{current} crashed on first launch; rolling back to v{}",
                marker.rollback_version));
            clear_marker_file(&dir);
            // Hold the exact build that just crashed from
            // auto-installing again for a day (an immediate
            // retry would loop install -> crash -> rollback).
            // Per-fingerprint with a 24-hour expiry, never
            // permanent: a re-patched asset has a different
            // fingerprint and installs normally, Reinstall /
            // patch forces this one, and a successful install
            // clears the record. No fingerprint, no record —
            // a version-only hold would also block re-patches.
            if !marker.target_fingerprint.is_empty() {
                let _ = write_state(&dir, ROLLED_BACK_FILE, &format!(
                    "{}\n{}", marker.target_fingerprint,
                    unix_now() + GUARD_MAX_SECS));
            }
            let note = if marker.rollback_version == current {
                format!(
                    "The patched build of version {current} crashed on its first launch, so the previous build was restored. The diagnostics log has the details.")
            } else {
                format!(
                    "Version {current} crashed on its first launch, so it was rolled back to version {}. The diagnostics log has the details.",
                    marker.rollback_version)
            };
            let _ = write_state(&dir, FAILURE_FILE, &note);
            if marker.rollback_kind == "files" {
                crate::diag::flush_force();
                return launch_files_rollback(&marker, &dir);
            }
            // Re-verify the kept installer against its
            // recorded fingerprint before running it.
            let fp: Vec<&str> =
                marker.rollback_fingerprint.split('|').collect();
            let info = ReleaseInfo {
                version: marker.rollback_version.clone(),
                installer_name: fp.first().copied()
                    .unwrap_or("").to_string(),
                installer_url: String::new(),
                html_url: marker.rollback_url.clone(),
                size: fp.get(1).and_then(|s| s.parse().ok())
                    .unwrap_or(0),
                updated_at: fp.get(2).copied()
                    .unwrap_or("").to_string(),
                digest: fp.get(3).copied()
                    .unwrap_or("").to_string(),
            };
            let installer = PathBuf::from(&marker.rollback_installer);
            let verified = std::fs::read(&installer)
                .map_err(|e| e.to_string())
                .and_then(|bytes| verify_installer_bytes(&info, &bytes));
            crate::diag::flush_force();
            match verified {
                Ok(()) => install_downloaded(&info, &installer)
                    .is_ok(),
                Err(e) => {
                    crate::diag::error(format!(
                        "update: rollback installer failed verification ({e}); staying on v{current}, use Manual: {}",
                        marker.rollback_url));
                    false
                }
            }
        }
    }
}


/// Expiry of a guard record (`fingerprint\nuntil-unix-secs`),
/// capped at GUARD_MAX_SECS after the file was written, so
/// no record can hold an asset for more than 24 hours —
/// including legacy rolled-back records written with no
/// expiry at all (their file mtime is the write time) and
/// records whose expiry is implausibly far out (clock moved).
/// None when there is no usable expiry: already expired.
fn guard_until(path: &Path, recorded: Option<i64>) -> Option<i64> {
    let written = std::fs::metadata(path).ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
    match (recorded, written) {
        (Some(until), Some(w)) => Some(until.min(w + GUARD_MAX_SECS)),
        (Some(until), None) => Some(until),
        (None, Some(w)) => Some(w + GUARD_MAX_SECS),
        (None, None) => None,
    }
}

/// Why automatic install of this exact asset is held, if
/// it is: it crashed on first launch and was rolled back
/// within the last day, or the last install attempt was
/// declined/failed within a day. Both guards are
/// per-fingerprint and expire within 24 hours; manual
/// Update now / Reinstall / patch bypass them, and a
/// different asset (re-patch or newer version) is never
/// held by an older asset's record.
pub fn auto_install_blocked_in(dir: &Path, info: &ReleaseInfo,
                               now: i64) -> Option<String> {
    let rolled = dir.join(ROLLED_BACK_FILE);
    if let Some(text) = read_trimmed(&rolled) {
        let mut lines = text.lines();
        let fp = lines.next().unwrap_or("").trim();
        // Legacy version-only records name no fingerprint, so
        // they cannot tell the crashed build from a re-patch;
        // they hold nothing.
        if fp == info.fingerprint() {
            let recorded: Option<i64> = lines.next()
                .and_then(|l| l.trim().parse().ok());
            if guard_until(&rolled, recorded)
                .map(|until| now < until).unwrap_or(false)
            {
                return Some(format!(
                    "v{} crashed on its first launch and was rolled back, so that exact build will not auto-install again for a day. A patched build will, and Reinstall / patch forces this one.",
                    info.version));
            }
        }
    }
    let backoff = dir.join(BACKOFF_FILE);
    if let Some(text) = read_trimmed(&backoff) {
        let mut lines = text.lines();
        let fp = lines.next().unwrap_or("").trim();
        let recorded: Option<i64> = lines.next()
            .and_then(|l| l.trim().parse().ok());
        if fp == info.fingerprint()
            && guard_until(&backoff, recorded)
                .map(|until| now < until).unwrap_or(false)
        {
            return Some(format!(
                "the last install attempt for v{} was declined or failed, so automatic install is paused for a day. Update now installs it right away.",
                info.version));
        }
    }
    None
}

pub fn auto_install_blocked(info: &ReleaseInfo)
    -> Option<String> {
    auto_install_blocked_in(&state_dir(), info, unix_now())
}

// ---- Pending VST3 swap (DAW has the plugin loaded) ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingSwapAction {
    /// Nothing staged.
    None,
    /// Staged but the DAW still has the VST3 loaded: wait.
    WaitForDawClose,
    /// Staged recently: the installer's own elevated waiter
    /// is presumably still polling, so the standalone must
    /// not spawn a second elevated swap (a duplicate UAC
    /// prompt) on top of it.
    WaitForInstallerWaiter,
    /// Staged and the target file is unlocked: swap now.
    SwapNow,
}

pub fn pending_swap_action(pending_exists: bool,
                           target_locked: bool,
                           waiter_may_be_running: bool)
    -> PendingSwapAction {
    if !pending_exists {
        PendingSwapAction::None
    } else if target_locked {
        PendingSwapAction::WaitForDawClose
    } else if waiter_may_be_running {
        PendingSwapAction::WaitForInstallerWaiter
    } else {
        PendingSwapAction::SwapNow
    }
}

/// Only a sharing/lock violation means a DAW has the VST3
/// loaded. Access denied (5) is just the Common Files ACL
/// refusing this non-elevated process — treating that as
/// "locked" would make the standalone backstop wait
/// forever after a reboot killed the installer's waiter,
/// when the elevated swap it launches would succeed.
pub fn lock_error_is_locked(raw_os_error: Option<i32>) -> bool {
    // ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION.
    matches!(raw_os_error, Some(32) | Some(33))
}

/// A loaded VST3 DLL is locked against writing on Windows;
/// opening it for write (without truncating) is the probe.
pub fn file_locked(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => false,
        Err(e) => lock_error_is_locked(e.raw_os_error()),
    }
}

fn registry_value(name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        return registry_read(
            HKLM, r"Software\MasteringReality", name);
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        None
    }
}

/// (pending file, target file) when the installer staged a
/// VST3 swap because the DAW had the plugin loaded.
pub fn pending_vst3_swap() -> Option<(PathBuf, PathBuf)> {
    let target = PathBuf::from(registry_value("PendingVST3")?);
    let install_dir = registry_install_dir()?;
    let pending = install_dir
        .join("pending-vst3").join("MasteringReality.vst3");
    if pending.is_file() {
        Some((pending, target))
    } else {
        None
    }
}

/// Backstop check from the standalone (opening + every
/// minute while open): if a VST3 swap is pending and the
/// DAW has closed, launch the elevated swap. Returns a
/// short status for the diagnostics line when pending.
pub fn complete_pending_vst3_swap() -> Option<String> {
    if !is_standalone() {
        return None;
    }
    // Windows-only mechanism: on macOS the bundle swap is
    // rename-based and completes during the install itself.
    #[cfg(not(windows))]
    {
        return None;
    }
    let (pending, target) = pending_vst3_swap()?;
    if let Some(dir) = pending.parent() {
        crate::diag::rotate_file_if_large(
            &dir.join("pending-vst3.log"),
            crate::diag::MAX_LOG_BYTES);
    }
    // The installer's elevated waiter polls for up to 7
    // days; for the first minutes after staging it is
    // presumably alive, and spawning our own elevated swap
    // would only duplicate its UAC prompt. After that (or
    // after a reboot killed it) this backstop takes over.
    let waiter_may_be_running = std::fs::metadata(&pending)
        .and_then(|m| m.modified()).ok()
        .and_then(|t| t.elapsed().ok())
        .map(|age| age < std::time::Duration::from_secs(600))
        .unwrap_or(false);
    match pending_swap_action(true, file_locked(&target),
                              waiter_may_be_running) {
        PendingSwapAction::WaitForDawClose => {
            crate::diag::log_line(
                "pending VST3 swap: DAW still has the plugin loaded; waiting for it to close".into());
            Some("VST3 update pending (close your DAW)".into())
        }
        PendingSwapAction::WaitForInstallerWaiter => {
            Some("VST3 update pending (finishing automatically)".into())
        }
        PendingSwapAction::SwapNow => {
            // One elevated launch per half hour per process:
            // a declined UAC prompt must not reappear every
            // minute. The next opening retries sooner.
            static LAST_LAUNCH: std::sync::atomic::AtomicI64 =
                std::sync::atomic::AtomicI64::new(0);
            let now = unix_now();
            let last = LAST_LAUNCH.load(
                std::sync::atomic::Ordering::Relaxed);
            if now - last < 1800 {
                return Some(
                    "VST3 update pending (will retry)".into());
            }
            LAST_LAUNCH.store(now,
                std::sync::atomic::Ordering::Relaxed);
            let log = pending.parent()
                .map(|d| d.join("pending-vst3.log"))
                .unwrap_or_else(|| PathBuf::from("pending-vst3.log"));
            // Elevated waiter: the shipped helper exe (copied
            // to the update cache under its real name) started
            // with the runas verb — one UAC prompt, no script.
            let launched = (|| -> Result<(), String> {
                let cache = update_cache_dir();
                std::fs::create_dir_all(&cache)
                    .map_err(|e| e.to_string())?;
                let cached = cache.join(HELPER_NAME);
                let installed = relaunch_path().parent()
                    .map(|d| d.join(HELPER_NAME))
                    .unwrap_or_else(|| PathBuf::from(HELPER_NAME));
                if installed.is_file() {
                    let _ = std::fs::copy(&installed, &cached);
                }
                if !cached.is_file() {
                    crate::diag::error(
                        "defender-relevant: update helper exe                          missing (quarantine-suspected); pending                          VST3 swap cannot complete".into());
                    return Err("update helper missing".into());
                }
                let params = format!(
                    "--pending-vst3-waiter \"{}\" \"{}\" \"{}\"",
                    pending.display(), target.display(),
                    log.display());
                crate::diag::log_spawn(
                    "pending-vst3-swap-launcher", HELPER_NAME,
                    &["--pending-vst3-waiter".into(),
                      "MasteringReality.vst3".into(),
                      "MasteringReality.vst3".into(),
                      "pending-vst3.log".into()],
                    "runas+SW_HIDE", None);
                crate::diag::shell_execute_runas(
                    &cached.to_string_lossy(), &params)
            })();
            match launched {
                Ok(()) => {
                    crate::diag::log_line(
                        "pending VST3 swap: DAW closed, completing the swap now".into());
                    Some("completing pending VST3 update".into())
                }
                Err(e) => {
                    crate::diag::error(format!(
                        "pending VST3 swap launch failed: {e}"));
                    Some("VST3 update pending".into())
                }
            }
        }
        PendingSwapAction::None => None,
    }
}

/// Back-compat name: download, verify, and hand off to the
/// silent/elevated helper (caller exits after Ok).
pub fn download_and_launch(info: &ReleaseInfo) -> Result<(), String> {
    install_update(info)
}

/// Manual fallback: open the release page in the browser so the
/// installer can be downloaded and run by hand.
pub fn open_release_page(info: &ReleaseInfo) -> Result<(), String> {
    require_standalone()?;
    let url = &info.html_url;
    let prefix = format!("https://github.com/{REPO}/releases/");
    if !url.starts_with(&prefix) {
        return Err(format!("refusing to open unexpected URL: {url}"));
    }
    open_url(url)
}

/// The real Downloads folder (registry-resolved on Windows, since it
/// may be redirected), falling back to the profile default.
pub fn downloads_dir() -> PathBuf {
    // Cached: the Downloads folder does not move within a
    // session.
    static CACHED: std::sync::OnceLock<PathBuf> =
        std::sync::OnceLock::new();
    CACHED.get_or_init(downloads_dir_uncached).clone()
}

fn downloads_dir_uncached() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(dir) = registry_read(
            HKCU,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
            "{374DE290-123F-4565-9164-39C4925E467B}")
        {
            if !dir.is_empty() {
                return PathBuf::from(dir);
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile).join("Downloads");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Downloads");
    }
    PathBuf::from(".")
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 1..].find('%') {
            let var = &rest[start + 1..start + 1 + end];
            out.push_str(&std::env::var(var).unwrap_or_default());
            rest = &rest[start + 1 + end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

/// Minimal PNG encoder (stored deflate blocks) for screenshots.
pub fn save_png_rgba(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        let mut crc_data = name.to_vec();
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    }
    // Raw scanlines with filter byte 0.
    let stride = width as usize * 4;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * stride..(y + 1) * stride]);
    }
    // zlib stream of stored blocks + adler32.
    let mut zlib = vec![0x78, 0x01];
    for block in raw.chunks(65535) {
        let last = block.as_ptr() as usize + block.len() >= raw.as_ptr() as usize + raw.len();
        zlib.push(if last { 1 } else { 0 });
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png).map_err(|e| e.to_string())
}

/// Capture the foreground window (the standalone app) to
/// Downloads/mastering-reality.png, overwritten each run.
/// egui's ViewportCommand::Screenshot is not delivered by the
/// baseview backend nih-plug uses, so this goes through Win32
/// (GetWindowDC + BitBlt + GetDIBits) directly.
pub fn capture_window_to_downloads() -> Result<String, String> {
    capture_window_to_downloads_named("mastering-reality.png")
}

/// Capture to Downloads/<name>, overwritten each run (screenshot
/// set: main / advisor / manual, Shawn).
pub fn capture_window_to_downloads_named(name: &str) -> Result<String, String> {
    let (w, h, rgba) = capture_foreground_rgba()?;
    let path = downloads_dir().join(name);
    save_png_rgba(&path, w, h, &rgba)?;
    Ok(name.to_string())
}

/// Grab the foreground window's pixels NOW, synchronously.
/// The screenshot-set sequence must call this before switching
/// overlays: capturing on a spawned thread raced the overlay
/// switch, so all three files showed whichever view was up
/// when the thread finally ran (Shawn: all three = Advisor).
/// PNG encoding/writing can still happen off-thread with the
/// returned buffer.
pub fn capture_foreground_rgba() -> Result<(u32, u32, Vec<u8>), String> {
    #[cfg(windows)]
    {
        capture_foreground_window()
    }
    #[cfg(not(windows))]
    {
        Err("screenshot capture is Windows-only".into())
    }
}

#[cfg(windows)]
fn capture_foreground_window() -> Result<(u32, u32, Vec<u8>), String> {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    type Hdc = *mut c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
    #[repr(C)]
    #[derive(Default)]
    struct BitmapInfoHeader {
        size: u32, width: i32, height: i32, planes: u16, bit_count: u16,
        compression: u32, size_image: u32, x_pels: i32, y_pels: i32,
        clr_used: u32, clr_important: u32,
    }
    extern "system" {
        fn GetForegroundWindow() -> Hwnd;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetDC(hwnd: Hwnd) -> Hdc;
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn CreateCompatibleBitmap(hdc: Hdc, w: i32, h: i32) -> *mut c_void;
        fn SelectObject(hdc: Hdc, obj: *mut c_void) -> *mut c_void;
        fn BitBlt(dst: Hdc, x: i32, y: i32, w: i32, h: i32,
                  src: Hdc, sx: i32, sy: i32, rop: u32) -> i32;
        fn GetDIBits(hdc: Hdc, bmp: *mut c_void, start: u32, lines: u32,
                     bits: *mut u8, info: *mut BitmapInfoHeader, usage: u32) -> i32;
        fn DeleteObject(obj: *mut c_void) -> i32;
        fn DeleteDC(hdc: Hdc) -> i32;
        fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    }
    const SRCCOPY: u32 = 0x00CC_0020;
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() { return Err("no foreground window".into()); }
        let mut rect = Rect::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return Err("could not read window size".into());
        }
        let w = (rect.right - rect.left).max(1);
        let h = (rect.bottom - rect.top).max(1);
        // Capture from the SCREEN DC at the window rect, not
        // GetWindowDC: the editor is an OpenGL surface, and
        // BitBlt from its window DC returns a stale frame —
        // all three screenshot-set files came out identical
        // (Shawn: main/advisor/manual all showed main; before
        // that, all Advisor). The screen DC holds the actual
        // composited pixels currently displayed.
        let win_dc = GetDC(std::ptr::null_mut());
        if win_dc.is_null() { return Err("could not get screen device context".into()); }
        let mem_dc = CreateCompatibleDC(win_dc);
        let bmp = CreateCompatibleBitmap(win_dc, w, h);
        if mem_dc.is_null() || bmp.is_null() {
            ReleaseDC(std::ptr::null_mut(), win_dc);
            return Err("could not create capture bitmap".into());
        }
        let old = SelectObject(mem_dc, bmp);
        let ok = BitBlt(mem_dc, 0, 0, w, h, win_dc,
                        rect.left, rect.top, SRCCOPY);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let mut info = BitmapInfoHeader {
            size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            width: w, height: -h, planes: 1, bit_count: 32,
            ..Default::default()
        };
        let lines = if ok != 0 {
            GetDIBits(mem_dc, bmp, 0, h as u32, bgra.as_mut_ptr(), &mut info, 0)
        } else { 0 };
        SelectObject(mem_dc, old);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(std::ptr::null_mut(), win_dc);
        if lines == 0 { return Err("window capture failed".into()); }
        // BGRA -> RGBA, force opaque.
        let mut rgba = Vec::with_capacity(bgra.len());
        for px in bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
        Ok((w as u32, h as u32, rgba))
    }
}

#[cfg(test)]
mod updater_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn info(version: &str, size: u64, updated: &str, digest: &str)
        -> ReleaseInfo {
        ReleaseInfo {
            version: version.into(),
            installer_name: expected_asset_name(version),
            installer_url: format!(
                "https://github.com/{REPO}/releases/download/v{version}/{}",
                expected_asset_name(version)),
            html_url: format!(
                "https://github.com/{REPO}/releases/tag/v{version}"),
            size,
            updated_at: updated.into(),
            digest: digest.into(),
        }
    }

    fn temp_state_dir() -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mr-updater-test-{}-{}",
            std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn standalone_is_exactly_one() {
        assert!(standalone_from(Some("1")));
        assert!(!standalone_from(Some("0")));
        assert!(!standalone_from(Some("true")));
        assert!(!standalone_from(Some("")));
        assert!(!standalone_from(None));
    }

    #[test]
    fn parse_release_picks_installer_and_fingerprint() {
        let asset = expected_asset_name("0.2.3");
        let json = serde_json::json!({
            "tag_name": "v0.2.3",
            "assets": [
                {"name": "notes.txt", "size": 10,
                 "updated_at": "2026-12-17T00:00:00Z", "digest": "",
                 "browser_download_url":
                     "https://github.com/shawnrodis/MasteringReality/releases/download/v0.2.3/notes.txt"},
                {"name": asset,
                 "size": 6661171,
                 "updated_at": "2026-12-17T14:04:37Z",
                 "digest": "sha256:abc123",
                 "browser_download_url":
                     format!("https://github.com/shawnrodis/MasteringReality/releases/download/v0.2.3/{asset}")}
            ]
        });
        let got = parse_release(&json).unwrap();
        assert_eq!(got.version, "0.2.3");
        assert_eq!(got.fingerprint(),
            format!("{asset}|6661171|2026-12-17T14:04:37Z|sha256:abc123"));
        assert_eq!(got.html_url,
            "https://github.com/shawnrodis/MasteringReality/releases/tag/v0.2.3");
    }

    #[test]
    fn parse_release_refuses_foreign_or_missing_installer() {
        let asset = expected_asset_name("9.9.9");
        let foreign = serde_json::json!({
            "tag_name": "v9.9.9",
            "assets": [{"name": asset,
                        "size": 1, "updated_at": "x", "digest": "",
                        "browser_download_url":
                            format!("https://example.com/{asset}")}]
        });
        assert!(parse_release(&foreign).is_err());
        // Draft/prerelease answers are refused outright.
        let pre = serde_json::json!({
            "tag_name": "v9.9.9", "prerelease": true, "assets": []});
        assert!(parse_release(&pre).is_err());
        // Another version's installer on the release is not a
        // fallback candidate: exact asset name only.
        let wrong = serde_json::json!({
            "tag_name": "v9.9.9",
            "assets": [{"name": expected_asset_name("9.9.8"),
                        "size": 1, "updated_at": "x", "digest": "",
                        "browser_download_url":
                            "https://github.com/shawnrodis/MasteringReality/releases/download/v9.9.9/x"}]});
        assert!(parse_release(&wrong).is_err());
        let none = serde_json::json!({"tag_name": "v0.2.3", "assets": []});
        assert!(parse_release(&none).is_err());
        let bad_tag = serde_json::json!({
            "tag_name": "nightly", "assets": []});
        assert!(parse_release(&bad_tag).is_err());
    }

    #[test]
    fn decide_version_patch_and_never_downgrade() {
        let cur = info("0.2.3", 100, "t1", "sha256:aaa");
        // Newer version wins regardless of baseline.
        assert_eq!(decide("0.2.3", &info("0.2.4", 100, "t1", "sha256:aaa"),
                          Some(&cur.fingerprint())),
                   UpdateKind::NewVersion);
        // Same version, swapped asset = patch.
        assert_eq!(decide("0.2.3", &info("0.2.3", 101, "t2", "sha256:bbb"),
                          Some(&cur.fingerprint())),
                   UpdateKind::Patch);
        // Same version, same fingerprint = up to date.
        assert_eq!(decide("0.2.3", &cur, Some(&cur.fingerprint())),
                   UpdateKind::UpToDate);
        // No baseline yet = up to date (baseline gets recorded).
        assert_eq!(decide("0.2.3", &cur, None), UpdateKind::UpToDate);
        // Older latest = never downgrade.
        assert_eq!(decide("0.2.3", &info("0.2.2", 100, "t1", "sha256:aaa"),
                          None),
                   UpdateKind::Older);
        assert!(is_newer("0.2.10", "0.2.9"));
        assert!(!is_newer("0.2.3", "0.2.3"));
        assert!(!is_newer("bogus", "0.2.3"));
    }

    #[test]
    fn apply_check_records_baseline_then_offers_patch() {
        let dir = temp_state_dir();
        let first = info("0.2.3", 100, "t1", "sha256:aaa");
        let out = apply_check_in(&dir, "0.2.3", first.clone());
        assert_eq!(out.kind, UpdateKind::UpToDate);
        assert!(!out.available());
        // Same asset again: still up to date.
        let out = apply_check_in(&dir, "0.2.3", first);
        assert_eq!(out.kind, UpdateKind::UpToDate);
        // Asset swapped in place: patch offered.
        let patched = info("0.2.3", 101, "t2", "sha256:bbb");
        let out = apply_check_in(&dir, "0.2.3", patched.clone());
        assert_eq!(out.kind, UpdateKind::Patch);
        assert!(out.available());
        // Dismissing does not record it: offered again next opening.
        let out = apply_check_in(&dir, "0.2.3", patched);
        assert_eq!(out.kind, UpdateKind::Patch);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_baseline_from_another_version_rebaselines() {
        let dir = temp_state_dir();
        // Baseline left by 0.2.2, this copy is 0.2.3 (manual
        // upgrade): not a phantom patch — re-baseline on the
        // current version's asset.
        let old = info("0.2.2", 100, "t1", "sha256:aaa");
        write_state(&dir, INSTALLED_FILE, &old.fingerprint()).unwrap();
        let cur = info("0.2.3", 100, "t1", "sha256:bbb");
        let out = apply_check_in(&dir, "0.2.3", cur.clone());
        assert_eq!(out.kind, UpdateKind::UpToDate);
        assert_eq!(read_trimmed(&dir.join(INSTALLED_FILE)).as_deref(),
                   Some(cur.fingerprint().as_str()));
        // A real same-version swap after that still offers a patch.
        let patched = info("0.2.3", 101, "t2", "sha256:ccc");
        let out = apply_check_in(&dir, "0.2.3", patched);
        assert_eq!(out.kind, UpdateKind::Patch);
        // A malformed baseline re-baselines the same way.
        write_state(&dir, INSTALLED_FILE, "garbage").unwrap();
        let out = apply_check_in(&dir, "0.2.3", cur.clone());
        assert_eq!(out.kind, UpdateKind::UpToDate);
        assert_eq!(read_trimmed(&dir.join(INSTALLED_FILE)).as_deref(),
                   Some(cur.fingerprint().as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_promotes_after_manual_install_and_reoffers_on_failure() {
        let dir = temp_state_dir();
        // Baseline at 0.2.2, update to 0.2.3 pending, then the
        // 0.2.3 copy opens: promoted, up to date, no nag loop.
        let old = info("0.2.2", 100, "t1", "sha256:aaa");
        apply_check_in(&dir, "0.2.2", old);
        let new = info("0.2.3", 100, "t1", "sha256:bbb");
        record_pending_in(&dir, &new).unwrap();
        let out = apply_check_in(&dir, "0.2.3", new.clone());
        assert_eq!(out.kind, UpdateKind::UpToDate);
        assert!(read_trimmed(&dir.join(PENDING_FILE)).is_none());
        // Install never landed (still the old copy): re-offered.
        record_pending_in(&dir, &new).unwrap();
        let out = apply_check_in(&dir, "0.2.2", new);
        assert_eq!(out.kind, UpdateKind::NewVersion);
        assert!(out.available());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failure_note_is_read_once() {
        let dir = temp_state_dir();
        write_state(&dir, FAILURE_FILE, "declined").unwrap();
        assert_eq!(take_failure_note_in(&dir).as_deref(), Some("declined"));
        assert_eq!(take_failure_note_in(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn landed_install_clears_stale_failure_as_success() {
        // Second-instance race: the install landed
        // (installed_fp == pending_fp) but a stale failure
        // note, both guards, and a spent staging survive.
        // Reconciling is success: everything stale is
        // claimed and cleared, nothing is reported failed.
        let dir = temp_state_dir();
        let rel = info("0.2.5", 100, "t1", "sha256:aaa");
        write_state(&dir, INSTALLED_FILE, &rel.fingerprint()).unwrap();
        record_pending_in(&dir, &rel).unwrap();
        write_state(&dir, FAILURE_FILE, "stale failure").unwrap();
        write_state(&dir, BACKOFF_FILE, "x").unwrap();
        write_state(&dir, ROLLED_BACK_FILE, "x").unwrap();
        record_staged_in(&dir, &rel, &dir.join("setup.exe")).unwrap();
        assert_eq!(reconcile_previous_install_in(&dir),
                   PreviousInstall::Landed(rel.fingerprint()));
        for name in [PENDING_FILE, FAILURE_FILE, BACKOFF_FILE,
                     ROLLED_BACK_FILE, STAGED_FILE] {
            assert!(!dir.join(name).exists(), "{name} not cleared");
        }
        // The installed baseline stays; no claimed leftovers.
        assert_eq!(read_trimmed(&dir.join(INSTALLED_FILE)).as_deref(),
                   Some(rel.fingerprint().as_str()));
        assert!(std::fs::read_dir(&dir).unwrap()
            .all(|e| !e.unwrap().file_name()
                .to_string_lossy().contains(".claimed-")));
        // Idempotent: a second instance / second call sees
        // nothing to report — no failure, no dump trigger.
        assert_eq!(reconcile_previous_install_in(&dir),
                   PreviousInstall::None);
        assert_eq!(take_failure_note_in(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unlanded_install_still_reports_failure_once() {
        let dir = temp_state_dir();
        let old = info("0.2.5", 100, "t1", "sha256:aaa");
        let new = info("0.2.5", 101, "t2", "sha256:bbb");
        write_state(&dir, INSTALLED_FILE, &old.fingerprint()).unwrap();
        record_pending_in(&dir, &new).unwrap();
        write_state(&dir, FAILURE_FILE, "declined").unwrap();
        assert_eq!(reconcile_previous_install_in(&dir),
                   PreviousInstall::Failed("declined".into()));
        // Pending stays for apply_check_in to re-offer from,
        // and the note is reported exactly once.
        assert_eq!(read_trimmed(&dir.join(PENDING_FILE)).as_deref(),
                   Some(new.fingerprint().as_str()));
        assert_eq!(reconcile_previous_install_in(&dir),
                   PreviousInstall::None);
        // Empty/absent fingerprints never read as landed.
        assert!(!installed_matches_pending(Some(""), Some("")));
        assert!(!installed_matches_pending(None, Some("x")));
        assert!(!installed_matches_pending(Some("x"), None));
        assert!(installed_matches_pending(Some(" x "), Some("x")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn lr_state(generated: serde_json::Value,
                last_success: serde_json::Value,
                stale_reason: serde_json::Value,
                update_state: &str) -> serde_json::Value {
        serde_json::json!({
            "generated_at": generated,
            "catalog": {
                "last_success_at": last_success,
                "stale_reason": stale_reason,
            },
            "apps": [
                {"id": "homestead", "label": "Homestead",
                 "installed_version": "1.0.0",
                 "latest_version": "1.0.0",
                 "update_state": "current"},
                {"id": "mastering-reality",
                 "label": "Mastering Reality",
                 "installed_version": "0.2.5",
                 "latest_version": "0.2.5",
                 "update_state": update_state},
            ],
        })
    }

    #[test]
    fn lr_fresh_current_or_owed_defers_background_check() {
        let now = 1_800_000_000;
        for state in ["current", "owed"] {
            let got = lr_deferral_decision(
                &lr_state(now.into(), now.into(),
                          serde_json::Value::Null, state),
                "0.2.5", now).unwrap();
            assert_eq!(got.update_state, state);
            assert_eq!(got.latest_version.as_deref(), Some("0.2.5"));
            assert_eq!(got.generated_age_secs, 0);
            assert_eq!(got.catalog_age_secs, 0);
        }
        // Boundary ages still defer; one second past, not.
        let edge = lr_state(
            (now - LR_GENERATED_MAX_AGE_SECS).into(),
            (now - LR_CATALOG_MAX_AGE_SECS).into(),
            serde_json::Value::Null, "current");
        assert!(lr_deferral_decision(&edge, "0.2.5", now).is_some());
        let past = lr_state(
            (now - LR_GENERATED_MAX_AGE_SECS - 1).into(),
            now.into(), serde_json::Value::Null, "current");
        assert!(lr_deferral_decision(&past, "0.2.5", now).is_none());
        let past = lr_state(
            now.into(),
            (now - LR_CATALOG_MAX_AGE_SECS - 1).into(),
            serde_json::Value::Null, "current");
        assert!(lr_deferral_decision(&past, "0.2.5", now).is_none());
        // RFC3339, epoch-ms, and numeric-string timestamps
        // all read as the same fresh instant.
        let rfc = lr_state(
            "2027-01-15T08:00:00Z".into(),
            "2027-01-15T03:00:00-05:00".into(),
            serde_json::Value::Null, "current");
        assert!(lr_deferral_decision(
            &rfc, "0.2.5", now).is_some(), "{rfc}");
        let ms = lr_state(
            (now * 1000).into(), now.to_string().into(),
            "".into(), "owed");
        assert!(lr_deferral_decision(&ms, "0.2.5", now).is_some());
    }

    #[test]
    fn lr_stale_unknown_or_absent_never_defers() {
        let now = 1_800_000_000;
        // Stale reason, unknown state, garbage timestamps,
        // and far-future timestamps all stand aside.
        for state in [
            lr_state(now.into(), now.into(),
                     "catalog fetch failed".into(), "current"),
            lr_state(now.into(), now.into(),
                     serde_json::Value::Null, "unknown"),
            lr_state("soon".into(), now.into(),
                     serde_json::Value::Null, "current"),
            lr_state((now + 3600).into(), now.into(),
                     serde_json::Value::Null, "current"),
            serde_json::json!({}),
            serde_json::json!({"generated_at": now,
                               "catalog": {"last_success_at": now},
                               "apps": []}),
        ] {
            assert!(lr_deferral_decision(&state, "0.2.5", now)
                    .is_none(), "{state}");
        }
        // An entry for a different installed copy is not
        // authoritative for this one.
        let other = lr_state(now.into(), now.into(),
                             serde_json::Value::Null, "current");
        assert!(lr_deferral_decision(&other, "0.2.6", now).is_none());
        // Log throttle: first line, then held for 30 min.
        assert!(lr_log_due(None, now));
        assert!(!lr_log_due(Some(now), now + 60));
        assert!(lr_log_due(Some(now), now + LR_LOG_THROTTLE_SECS));
        // Paths: Documents only off macOS; Application
        // Support ONLY on macOS (no Documents fallback);
        // the override (folder or full state.json path) is
        // exclusive either way, blank means no override.
        let docs = Path::new("/docs");
        let support = Path::new("/support");
        let docs_state =
            docs.join("Launching Reality/state.json");
        let support_state =
            support.join("Launching Reality/state.json");
        assert_eq!(
            lr_state_candidates_from(None, docs, None),
            vec![docs_state.clone()]);
        assert_eq!(
            lr_state_candidates_from(
                None, docs, Some(support)),
            vec![support_state.clone()]);
        assert_eq!(
            lr_state_candidates_from(
                Some("/lr"), docs, Some(support)),
            vec![PathBuf::from("/lr/state.json")]);
        assert_eq!(
            lr_state_candidates_from(
                Some("/lr/state.json"), docs, Some(support)),
            vec![PathBuf::from("/lr/state.json")]);
        assert_eq!(
            lr_state_candidates_from(
                Some("  "), docs, Some(support)),
            vec![support_state.clone()]);
        // Guard: no macOS candidate is a Documents path.
        assert!(lr_state_candidates_from(
            None, docs, Some(support)).iter().all(|p|
            !p.components().any(|c|
                c.as_os_str() == "Documents")));
        // Pick: first existing wins, probing stops there.
        let both = vec![support_state.clone(),
                        docs_state.clone()];
        let probes = AtomicUsize::new(0);
        assert_eq!(
            pick_lr_state_path(&both, |_| {
                probes.fetch_add(1, Ordering::SeqCst);
                true
            }),
            support_state);
        assert_eq!(probes.load(Ordering::SeqCst), 1);
        assert_eq!(
            pick_lr_state_path(&both, |p| p == docs_state),
            docs_state);
        // None existing: the last candidate, whose read
        // simply fails like a missing file always did.
        assert_eq!(
            pick_lr_state_path(&both, |_| false),
            docs_state);
    }

    #[test]
    fn sha256_matches_standard_vectors() {
        assert_eq!(sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    }

    #[test]
    fn verify_installer_checks_size_magic_and_digest() {
        let mut bytes = vec![0u8; 100_001];
        // Platform asset magic: MZ installer / DMG koly trailer.
        if expected_asset_name("0.2.3").ends_with(".dmg") {
            let n = bytes.len();
            bytes[n - 512..n - 508].copy_from_slice(b"koly");
        } else {
            bytes[0] = b'M';
            bytes[1] = b'Z';
        }
        let digest = format!("sha256:{}", sha256_hex(&bytes));
        let good = info("0.2.3", bytes.len() as u64, "t", &digest);
        assert!(verify_installer_bytes(&good, &bytes).is_ok());
        // Fail-closed: no digest, a non-sha256 digest, or a
        // malformed one refuses automatic install and offers
        // Manual instead of skipping SHA-256 verification.
        for bad in ["", "md5:abc123", "sha256:abc123",
                    "sha256:zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"] {
            let no_digest = info("0.2.3", bytes.len() as u64, "t", bad);
            let err = verify_installer_bytes(&no_digest, &bytes)
                .unwrap_err();
            assert!(err.contains("Manual"), "digest {bad:?}: {err}");
            assert!(required_sha256(&no_digest).is_err());
        }
        let wrong_size = info("0.2.3", 999, "t", &digest);
        assert!(verify_installer_bytes(&wrong_size, &bytes).is_err());
        let wrong_digest = info("0.2.3", bytes.len() as u64, "t",
            "sha256:0000000000000000000000000000000000000000000000000000000000000000");
        assert!(verify_installer_bytes(&wrong_digest, &bytes).is_err());
        let mut not_pe = bytes.clone();
        not_pe[0] = b'X';
        assert!(verify_installer_bytes(&good, &not_pe).is_err());
        assert!(verify_installer_bytes(&good, b"MZ tiny").is_err());
    }

    #[test]
    fn no_defender_heuristic_children() {
        // The 2026-12-28 Defender hardening: no the old script host,
        // reg.exe, cmd, or the rundll host children anywhere in the
        // app, helper, or installer; updates run through the
        // named helper exe from the LocalAppData cache.
        for src in [include_str!("updater.rs"),
                    include_str!("diag.rs"),
                    include_str!("bin/mastering_reality_update_helper.rs"),
                    include_str!("../installer/installer.nsi")] {
            for bad in [concat!("Execution", "Policy"),
                        concat!("power", "shell"),
                        concat!("rundll", "32"),
                        concat!("Command::new(\"", "reg\""),
                        concat!("Command::new(\"", "cmd\"")] {
                assert!(!src.to_lowercase().contains(
                    &bad.to_lowercase()),
                    "Defender-heuristic child found: {bad}");
            }
        }
        // Cache paths are real names under UpdateCache.
        assert_eq!(HELPER_NAME,
                   "MasteringRealityUpdateHelper.exe");
        assert!(update_cache_dir().ends_with("UpdateCache"));
        assert_eq!(cache_label(
            Path::new(r"C:\Users\x\AppData\Local\MasteringReality\UpdateCache\MasteringReality-Setup-0.2.5.exe")),
            "UpdateCache/MasteringReality-Setup-0.2.5.exe");
        // VERSIONINFO ships in the exe/dll/helper resource.
        let rc = include_str!("../assets/app.rc");
        for want in ["VERSIONINFO", "CompanyName",
                     "Shawn Rodis", "FileDescription",
                     "ProductName", "FileVersion"] {
            assert!(rc.contains(want), "app.rc missing {want}");
        }
    }

    #[test]
    fn every_windows_spawn_hides_its_console() {
        // GUI app: a console child without CREATE_NO_WINDOW
        // gets a visible console (stray empty cmd.exe). Every
        // Windows Command::new in updater/diag must be paired
        // with hide_console nearby; no other module spawns
        // processes at all, and there are no batch helpers
        // (a batch file always gets a console).
        for src in [include_str!("editor.rs"), include_str!("lib.rs"),
                    include_str!("main.rs"), include_str!("presets.rs"),
                    include_str!("dsp.rs"), include_str!("loudness.rs"),
                    include_str!("analysis.rs"), include_str!("layout.rs")] {
            assert!(!src.contains(concat!("Command::", "new")),
                    "process spawn outside updater/diag");
        }
        for src in [include_str!("updater.rs"),
                    include_str!("diag.rs"),
                    include_str!("../installer/installer.nsi")] {
            assert!(!src.contains(concat!(".b", "at"))
                    && !src.contains(concat!(".c", "md\"")),
                    "batch helper found");
        }
        for src in [include_str!("updater.rs"),
                    include_str!("diag.rs")] {
            // Production code only: the tests below name the
            // banned children in concat! strings.
            let src = src.split("#[cfg(test)]").next().unwrap_or(src);
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                if !line.contains(concat!("Command::", "new(")) {
                    continue;
                }
                // The only Windows child is the named update
                // helper, spawned by path variable.
                let windows_child = line.contains(
                    concat!("Command::", "new(&cached)"));
                // The only other children are non-Windows
                // (open/xdg-open/sw_vers//bin/sh, cfg-gated).
                let non_windows_child = ["\"open\"", "\"xdg-open\"",
                    "\"sw_vers\"", "\"/bin/sh\""]
                    .iter().any(|n| line.contains(
                        &format!(concat!("Command::", "new({})"), n)));
                assert!(windows_child || non_windows_child,
                        "unclassified spawn at line {}: {line}", i + 1);
                if windows_child {
                    let window = lines[i..(i + 14).min(lines.len())]
                        .join("\n");
                    assert!(window.contains("hide_console"),
                        "unhidden spawn at line {}: {line}", i + 1);
                }
            }
        }
    }

    #[test]
    fn periodic_schedule_and_audio_staging_decision() {
        // Periodic cadence: every 6 hours while open, quiet
        // wait a full minute.
        assert_eq!(UPDATE_CHECK_INTERVAL,
                   std::time::Duration::from_secs(6 * 60 * 60));
        // Jitter adds 0..=~5 minutes, never subtracts.
        for seed in [0u64, 1, 300, 301, u64::MAX] {
            let got = jittered_periodic_interval(seed);
            assert!(got >= UPDATE_CHECK_INTERVAL
                    && got <= UPDATE_CHECK_INTERVAL
                        + std::time::Duration::from_secs(300),
                    "seed {seed}: {got:?}");
        }
        assert_eq!(jittered_periodic_interval(0),
                   UPDATE_CHECK_INTERVAL);
        assert_eq!(STAGED_QUIET,
                   std::time::Duration::from_secs(60));
        // Silence (-70) installs immediately; audio above
        // -60 dB on either meter stages until quiet.
        assert!(!audio_active(-70.0, -70.0));
        assert!(!audio_active(-60.0, -60.0));
        assert!(audio_active(-12.0, -70.0));
        assert!(audio_active(-70.0, -14.0));
        // No deferral = install as soon as found (no rollout
        // delay); each quiet reason alone still defers.
        assert!(!DeferReasons::default().any());
        assert!(DeferReasons { audio: true,
                               ..Default::default() }.any());
        assert!(DeferReasons { fullscreen: true,
                               ..Default::default() }.any());
    }

    #[test]
    fn staged_installer_matches_only_its_release() {
        let dir = temp_state_dir();
        let installer = dir.join("MasteringReality-Setup-0.2.4.exe");
        std::fs::write(&installer, b"MZ").unwrap();
        let rel = info("0.2.4", 100, "t1", "sha256:aaa");
        record_staged_in(&dir, &rel, &installer).unwrap();
        assert_eq!(staged_installer_in(&dir, &rel),
                   Some(installer.clone()));
        // A same-version patch supersedes the staging: the old
        // staged installer must never be installed for it.
        let patched = info("0.2.4", 101, "t2", "sha256:bbb");
        assert_eq!(staged_installer_in(&dir, &patched), None);
        // A newer version likewise.
        let newer = info("0.2.5", 100, "t1", "sha256:aaa");
        assert_eq!(staged_installer_in(&dir, &newer), None);
        // Missing file = no staging; clearing removes the record.
        std::fs::remove_file(&installer).unwrap();
        assert_eq!(staged_installer_in(&dir, &rel), None);
        std::fs::write(&installer, b"MZ").unwrap();
        clear_staged_in(&dir);
        assert_eq!(staged_installer_in(&dir, &rel), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn unix_utc(y: i64, m: i64, d: i64, h: i64, min: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600 + min * 60
    }

    #[test]
    fn eastern_clock_with_dst() {
        // Status-line clock only.
        assert_eq!(eastern_offset_hours(unix_utc(2026, 7, 1, 17, 0)), -4);
        assert_eq!(eastern_offset_hours(unix_utc(2026, 12, 24, 18, 0)), -5);
        assert_eq!(format_eastern_hm(unix_utc(2026, 12, 24, 18, 5)),
                   "13:05 ET");
    }

    #[test]
    fn changelog_note_once_after_version_change() {
        let dir = temp_state_dir();
        // Fresh install: no note.
        assert_eq!(changelog_due_in(&dir, "0.2.4"), None);
        record_last_seen_in(&dir, "0.2.3");
        assert_eq!(changelog_due_in(&dir, "0.2.4").as_deref(),
                   Some("0.2.3"));
        record_last_seen_in(&dir, "0.2.4");
        assert_eq!(changelog_due_in(&dir, "0.2.4"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_launch_guard_decisions() {
        let marker = FirstLaunchMarker {
            target_version: "0.2.4".into(),
            attempts: 0,
            rollback_version: "0.2.3".into(),
            rollback_fingerprint:
                "MasteringReality-Setup-0.2.3.exe|100|t|sha256:aaa".into(),
            rollback_installer: r"C:\state\rollback.exe".into(),
            rollback_url:
                "https://github.com/shawnrodis/MasteringReality/releases/tag/v0.2.3".into(),
            target_fingerprint:
                "MasteringReality-Setup-0.2.4.exe|200|t|sha256:bbb".into(),
            rollback_kind: "installer".into(),
            rollback_standalone_dest: String::new(),
            rollback_vst3_dest: String::new(),
        };
        // Install never landed (still old version): clear.
        assert_eq!(guard_decision(&marker, "0.2.3", None),
                   GuardDecision::ClearAndContinue);
        // First launch of the new version: count it.
        assert_eq!(guard_decision(&marker, "0.2.4", None),
                   GuardDecision::CountAttempt);
        // Second launch without the editor clearing: rollback.
        let mut crashed = marker.clone();
        crashed.attempts = 1;
        assert_eq!(guard_decision(&crashed, "0.2.4", None),
                   GuardDecision::Rollback);
        // Marker round-trips through the state dir.
        let dir = temp_state_dir();
        write_first_launch_marker_in(&dir, &marker).unwrap();
        assert_eq!(read_first_launch_marker_in(&dir), Some(marker));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_version_patch_guard_and_files_backup() {
        let target_fp =
            "MasteringReality-Setup-0.2.4.exe|201|t2|sha256:ccc";
        let old_fp =
            "MasteringReality-Setup-0.2.4.exe|200|t1|sha256:bbb";
        let marker = FirstLaunchMarker {
            target_version: "0.2.4".into(),
            attempts: 0,
            rollback_version: "0.2.4".into(),
            rollback_fingerprint: old_fp.into(),
            rollback_installer: r"C:\state\rollback-files".into(),
            rollback_url:
                "https://github.com/shawnrodis/MasteringReality/releases/tag/v0.2.4".into(),
            target_fingerprint: target_fp.into(),
            rollback_kind: "files".into(),
            rollback_standalone_dest:
                r"C:\Program Files\Mastering Reality\MasteringReality.exe".into(),
            rollback_vst3_dest:
                r"C:\Program Files\Common Files\VST3\MasteringReality.vst3\Contents\x86_64-win\MasteringReality.vst3".into(),
        };
        // Patch never landed (installed fingerprint is still
        // the old build's): clear, do not count the old
        // build's launch as the patch's first launch.
        assert_eq!(
            guard_decision(&marker, "0.2.4", Some(old_fp)),
            GuardDecision::ClearAndContinue);
        assert_eq!(guard_decision(&marker, "0.2.4", None),
                   GuardDecision::ClearAndContinue);
        // Patch landed (helper recorded its fingerprint):
        // first launch counts, second without proof rolls back.
        assert_eq!(
            guard_decision(&marker, "0.2.4", Some(target_fp)),
            GuardDecision::CountAttempt);
        let mut crashed = marker.clone();
        crashed.attempts = 1;
        assert_eq!(
            guard_decision(&crashed, "0.2.4", Some(target_fp)),
            GuardDecision::Rollback);
        // Marker round-trips, files fields included.
        let dir = temp_state_dir();
        write_first_launch_marker_in(&dir, &marker).unwrap();
        assert_eq!(read_first_launch_marker_in(&dir),
                   Some(marker.clone()));
        // A marker from an older build (7 lines) still parses
        // as an installer rollback.
        write_state(&dir, FIRST_LAUNCH_FILE,
            "0.2.4\n0\n0.2.3\nfp-old\nC:\\state\\rollback.exe\nhttps://example.invalid\nfp-new")
            .unwrap();
        let old = read_first_launch_marker_in(&dir).unwrap();
        assert_eq!(old.rollback_kind, "installer");
        assert_eq!(old.target_fingerprint, "fp-new");
        // Files backup copies and verifies both binaries.
        let src = temp_state_dir();
        std::fs::create_dir_all(&src).unwrap();
        let exe = src.join("MasteringReality.exe");
        let vst3 = src.join("MasteringReality.vst3");
        std::fs::write(&exe, b"MZ-standalone").unwrap();
        std::fs::write(&vst3, b"MZ-vst3").unwrap();
        let backup = backup_current_files_in(
            &dir, &exe, Some(&vst3)).unwrap();
        assert_eq!(
            std::fs::read(backup.join("MasteringReality.exe"))
                .unwrap(),
            b"MZ-standalone");
        assert_eq!(
            std::fs::read(backup.join("MasteringReality.vst3"))
                .unwrap(),
            b"MZ-vst3");
        // A non-binary standalone refuses the backup (the
        // update then proceeds without a guard, logged).
        std::fs::write(&exe, b"not a binary").unwrap();
        assert!(backup_current_files_in(&dir, &exe, None)
            .is_err());
        // Rollback runs through the helper exe job, not a
        // script; the marker carries everything it needs.
        assert_eq!(marker.rollback_kind, "files");
        assert!(!marker.rollback_standalone_dest.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn mac_install_and_rollback_scripts() {
        let install = mac_install_script(
            Path::new("/tmp/MasteringReality-macOS-v0.2.5.dmg"),
            Path::new("/Applications/Mastering Reality.app"),
            Path::new("/Users/x/Library/Audio/Plug-Ins/VST3/MasteringReality.vst3"),
            Path::new("/Users/x/Library/Application Support/MasteringReality"),
            "MasteringReality-macOS-v0.2.5.dmg|100|t|sha256:aaa",
            4242,
            "https://github.com/shawnrodis/MasteringReality/releases/tag/v0.2.5");
        assert!(install.contains("hdiutil attach -nobrowse -readonly"));
        assert!(install.contains("hdiutil detach"));
        assert!(install.contains("ditto"));
        assert!(!install.contains("unzip"));
        assert!(install.contains("xattr -dr com.apple.quarantine"));
        assert!(install.contains("codesign --force --deep --sign -"));
        assert!(install.contains("installed-fingerprint.txt"));
        assert!(install.contains("update-backoff.txt"));
        assert!(install.contains("helper start: app=Mastering Reality context=update-helper"));
        assert!(install.contains("helper exit: app=Mastering Reality context=update-helper"));
        assert!(!install.contains("__DMG__"));
        assert!(!install.contains("\\$"));
        let marker = FirstLaunchMarker {
            target_version: "0.2.5".into(),
            attempts: 1,
            rollback_version: "0.2.5".into(),
            rollback_fingerprint: "old-fp".into(),
            rollback_installer: "/state/rollback-files".into(),
            rollback_url: "https://example.invalid".into(),
            target_fingerprint: "new-fp".into(),
            rollback_kind: "files".into(),
            rollback_standalone_dest:
                "/Applications/Mastering Reality.app".into(),
            rollback_vst3_dest:
                "/Users/x/Library/Audio/Plug-Ins/VST3/MasteringReality.vst3".into(),
        };
        let rollback = mac_rollback_script(
            &marker, Path::new("/state"), 4242);
        assert!(rollback.contains("Mastering Reality.app"));
        assert!(rollback.contains("installed-fingerprint.txt"));
        assert!(!rollback.contains("rolled-back-fingerprint"));
        assert!(!rollback.contains("__BACKUP__"));
        // Bundle backup copies app + VST3 trees.
        let dir = temp_state_dir();
        let src = temp_state_dir();
        let app = src.join("Mastering Reality.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(
            app.join("Contents/MacOS/MasteringReality"), b"bin")
            .unwrap();
        let vst3 = src.join("MasteringReality.vst3");
        std::fs::create_dir_all(vst3.join("Contents/MacOS")).unwrap();
        std::fs::write(
            vst3.join("Contents/MacOS/MasteringReality"), b"vst")
            .unwrap();
        let backup = backup_current_bundles_in(
            &dir, &app, Some(&vst3)).unwrap();
        assert!(backup
            .join("Mastering Reality.app/Contents/MacOS/MasteringReality")
            .is_file());
        assert!(backup
            .join("MasteringReality.vst3/Contents/MacOS/MasteringReality")
            .is_file());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn defer_reasons_and_fullscreen_rect() {
        assert!(!DeferReasons::default().any());
        let d = DeferReasons { audio: true, fullscreen: true };
        assert!(d.any());
        assert!(d.describe().contains("audio is playing"));
        assert!(d.describe().contains("fullscreen"));
        assert!(covers_screen((0, 0, 2560, 1440), (2560, 1440)));
        assert!(covers_screen((-8, -8, 2568, 1448), (2560, 1440)));
        assert!(!covers_screen((100, 100, 2000, 1200), (2560, 1440)));
    }

    #[test]
    fn pending_vst3_swap_waits_for_daw_close() {
        assert_eq!(pending_swap_action(false, false, false),
                   PendingSwapAction::None);
        assert_eq!(pending_swap_action(false, true, false),
                   PendingSwapAction::None);
        assert_eq!(pending_swap_action(true, true, false),
                   PendingSwapAction::WaitForDawClose);
        assert_eq!(pending_swap_action(true, true, true),
                   PendingSwapAction::WaitForDawClose);
        // Freshly staged: the installer's waiter owns it.
        assert_eq!(pending_swap_action(true, false, true),
                   PendingSwapAction::WaitForInstallerWaiter);
        assert_eq!(pending_swap_action(true, false, false),
                   PendingSwapAction::SwapNow);
        // Sharing/lock violations mean a DAW has it loaded;
        // access denied is only the folder ACL.
        assert!(lock_error_is_locked(Some(32)));
        assert!(lock_error_is_locked(Some(33)));
        assert!(!lock_error_is_locked(Some(5)));
        assert!(!lock_error_is_locked(None));
        // Lock probe: missing file is not locked; a plain
        // writable file is not locked.
        let dir = temp_state_dir();
        let f = dir.join("MasteringReality.vst3");
        assert!(!file_locked(&f));
        std::fs::write(&f, b"MZ").unwrap();
        assert!(!file_locked(&f));
        // The waiter is the helper exe, staged under its
        // real name (see no_defender_heuristic_children).
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_install_blocked_by_rollback_and_backoff() {
        let dir = temp_state_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let bad = info("0.2.4", 200, "t2", "sha256:bbb");
        let patched = info("0.2.4", 201, "t3", "sha256:ccc");
        let newer = info("0.2.5", 300, "t4", "sha256:ddd");
        assert_eq!(auto_install_blocked_in(&dir, &bad, 1000),
                   None);
        // Rolled-back exact asset: held until its expiry
        // (<=24 h), then free; a re-patch or a newer version
        // is never held by it.
        write_state(&dir, ROLLED_BACK_FILE,
                    &format!("{}\n{}", bad.fingerprint(), 2000))
            .unwrap();
        assert!(auto_install_blocked_in(&dir, &bad, 1999)
            .unwrap().contains("rolled back"));
        assert_eq!(auto_install_blocked_in(&dir, &bad, 2000),
                   None);
        assert_eq!(auto_install_blocked_in(&dir, &patched, 1000),
                   None);
        assert_eq!(auto_install_blocked_in(&dir, &newer, 1000),
                   None);
        // Legacy record with no expiry: capped at 24 h after
        // it was written, never permanent.
        write_state(&dir, ROLLED_BACK_FILE,
                    &bad.fingerprint()).unwrap();
        let written = unix_now();
        assert!(auto_install_blocked_in(&dir, &bad, written)
            .is_some());
        assert_eq!(auto_install_blocked_in(
            &dir, &bad, written + GUARD_MAX_SECS + 60), None);
        // An expiry implausibly far out is capped the same way.
        write_state(&dir, ROLLED_BACK_FILE, &format!(
            "{}\n{}", bad.fingerprint(),
            written + 10 * GUARD_MAX_SECS)).unwrap();
        assert_eq!(auto_install_blocked_in(
            &dir, &bad, written + GUARD_MAX_SECS + 60), None);
        // Legacy version-only record names no fingerprint, so
        // it cannot hold a re-patch (or anything).
        write_state(&dir, ROLLED_BACK_FILE, "version:0.2.4")
            .unwrap();
        assert_eq!(auto_install_blocked_in(&dir, &bad, 1000),
                   None);
        assert_eq!(auto_install_blocked_in(&dir, &patched, 1000),
                   None);
        assert_eq!(auto_install_blocked_in(&dir, &newer, 1000),
                   None);
        let _ = std::fs::remove_file(dir.join(ROLLED_BACK_FILE));
        // Declined/failed install: held for a day, then free.
        write_state(&dir, BACKOFF_FILE,
                    &format!("{}\n{}", bad.fingerprint(), 2000))
            .unwrap();
        assert!(auto_install_blocked_in(&dir, &bad, 1999)
            .unwrap().contains("paused for a day"));
        assert_eq!(auto_install_blocked_in(&dir, &bad, 2000),
                   None);
        assert_eq!(auto_install_blocked_in(&dir, &patched, 1999),
                   None);
        // A successful install clears both guards.
        write_state(&dir, ROLLED_BACK_FILE,
                    &format!("{}\n{}", bad.fingerprint(), 2000))
            .unwrap();
        record_installed_in(&dir, &patched.fingerprint()).unwrap();
        assert!(!dir.join(ROLLED_BACK_FILE).exists());
        assert!(!dir.join(BACKOFF_FILE).exists());
        assert_eq!(auto_install_blocked_in(&dir, &bad, 1000),
                   None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn defender_error_classification() {
        assert!(crate::diag::classify_os_error(226)
            .contains("quarantined"));
        assert!(crate::diag::classify_os_error(1223)
            .contains("uac-cancelled"));
        assert!(crate::diag::classify_os_error(5)
            .contains("block suspected"));
    }

}
