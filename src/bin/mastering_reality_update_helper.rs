//! Mastering Reality Windows update/rollback helper.
//!
//! A small GUI-subsystem exe (no console, VERSIONINFO + icon
//! embedded like the standalone) that replaces the old hidden
//! the old script host helpers: Defender heuristics treat
//! hidden script-host children that spawn silent elevated installers as trojan
//! behaviour, while a named, versioned helper exe doing the
//! same documented steps is ordinary updater behaviour.
//!
//! The standalone copies this exe to
//! %LOCALAPPDATA%\MasteringReality\UpdateCache\ under its real
//! name and spawns it with a job JSON (argv[1]); the installer
//! ships it beside the standalone and runs the
//! pending-VST3-waiter mode from the pending-vst3 folder.
//! Modes: update, rollback, rollback-inner (elevated),
//! pending-vst3-waiter. Every step appends a sanitized line
//! (basenames and labels only, never profile paths) to the
//! job's log, bounded by 1 MiB rotation. A panic writes to
//! the same log before dying.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_LOG_BYTES: u64 = 1024 * 1024;
const HELPER_NAME: &str = "MasteringRealityUpdateHelper.exe";

#[derive(Default)]
struct Job {
    mode: String, // update | rollback | rollback-inner
    pid: u32,
    installer: String,
    relaunch: String,
    state_dir: String,
    fingerprint: String,
    release_url: String,
    backup_dir: String,
    standalone_dest: String,
    vst3_dest: String,
    restored_fingerprint: String,
    log: String,
}

fn timestamp() -> String {
    // Seconds since epoch is enough to order helper lines;
    // the app log carries wall-clock timestamps.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("epoch={secs}")
}

fn rotate(path: &Path) {
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
        > MAX_LOG_BYTES
    {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
}

fn log_to(path: &Path, msg: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    rotate(path);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{} helper: {msg}", timestamp());
    }
}

fn base(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

/// Defender-relevant classification of a Windows error code,
/// shared shape with the app log: a quarantined/blocked file
/// must be distinguishable from an ordinary failure.
fn classify(code: i32) -> &'static str {
    match code {
        2 | 3 => "not-found (quarantine-suspected if the file was installed)",
        5 => "access-denied (Defender/SmartScreen block suspected)",
        32 | 33 => "sharing-violation (file locked, e.g. DAW has the VST3 loaded)",
        225 => "virus-infected/blocked by antivirus",
        226 => "virus-deleted (quarantined by antivirus)",
        1223 => "uac-cancelled (elevation declined)",
        _ => "other",
    }
}

fn log(job: &Job, msg: &str) {
    log_to(Path::new(&job.log), msg);
}

#[cfg(windows)]
fn wait_pid(pid: u32, timeout_ms: u32) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32)
            -> *mut std::ffi::c_void;
        fn WaitForSingleObject(handle: *mut std::ffi::c_void, ms: u32)
            -> u32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return true; // already gone
        }
        let r = WaitForSingleObject(handle, timeout_ms);
        CloseHandle(handle);
        r == 0 // WAIT_OBJECT_0
    }
}
#[cfg(not(windows))]
fn wait_pid(_pid: u32, _timeout_ms: u32) -> bool {
    true
}

/// ShellExecuteExW with a verb ("runas" for the UAC prompt,
/// "open" otherwise), waiting for the child and returning its
/// exit code. Err carries the Win32 error (1223 = the user
/// declined the UAC prompt) so the log can name the outcome.
#[cfg(windows)]
fn shell_execute_wait(
    verb: &str,
    file: &str,
    params: &str,
    show: i32,
) -> Result<i32, i32> {
    #[repr(C)]
    struct ShellExecuteInfoW {
        cb_size: u32,
        f_mask: u32,
        hwnd: *mut std::ffi::c_void,
        lp_verb: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show: i32,
        h_inst_app: *mut std::ffi::c_void,
        lp_id_list: *mut std::ffi::c_void,
        lp_class: *const u16,
        hkey_class: *mut std::ffi::c_void,
        dw_hot_key: u32,
        h_icon: *mut std::ffi::c_void,
        h_process: *mut std::ffi::c_void,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn WaitForSingleObject(handle: *mut std::ffi::c_void, ms: u32)
            -> u32;
        fn GetExitCodeProcess(
            handle: *mut std::ffi::c_void,
            code: *mut u32,
        ) -> i32;
        fn GetLastError() -> u32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    let verb_w = wide(verb);
    let file_w = wide(file);
    let params_w = wide(params);
    let mut info = ShellExecuteInfoW {
        cb_size: std::mem::size_of::<ShellExecuteInfoW>() as u32,
        f_mask: 0x0000_0040, // SEE_MASK_NOCLOSEPROCESS
        hwnd: std::ptr::null_mut(),
        lp_verb: verb_w.as_ptr(),
        lp_file: file_w.as_ptr(),
        lp_parameters: params_w.as_ptr(),
        lp_directory: std::ptr::null(),
        n_show: show,
        h_inst_app: std::ptr::null_mut(),
        lp_id_list: std::ptr::null_mut(),
        lp_class: std::ptr::null(),
        hkey_class: std::ptr::null_mut(),
        dw_hot_key: 0,
        h_icon: std::ptr::null_mut(),
        h_process: std::ptr::null_mut(),
    };
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(GetLastError() as i32);
        }
        if info.h_process.is_null() {
            return Ok(0);
        }
        WaitForSingleObject(info.h_process, u32::MAX);
        let mut code: u32 = 0;
        GetExitCodeProcess(info.h_process, &mut code);
        CloseHandle(info.h_process);
        Ok(code as i32)
    }
}
#[cfg(not(windows))]
fn shell_execute_wait(
    _verb: &str,
    _file: &str,
    _params: &str,
    _show: i32,
) -> Result<i32, i32> {
    Err(-1)
}

fn relaunch(job: &Job, exe: &str) {
    if exe.is_empty() || !Path::new(exe).exists() {
        log(job, &format!(
            "relaunch skipped: {} missing (defender-relevant: \
             quarantine-suspected if it was installed)",
            base(exe)));
        return;
    }
    let mut cmd = std::process::Command::new(exe);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    match cmd.spawn() {
        Ok(child) => log(job, &format!(
            "spawn app=MasteringReality context=relaunch exe={} \
             pid={} flags=DETACHED_PROCESS parent_pid={}",
            base(exe),
            child.id(),
            std::process::id())),
        Err(e) => log(job, &format!(
            "relaunch failed: {e} [{}]",
            classify(e.raw_os_error().unwrap_or(-1)))),
    }
}

fn write_state(dir: &Path, name: &str, contents: &str) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(name), contents);
}

fn run_update(job: &Job) {
    let state = PathBuf::from(&job.state_dir);
    let started = std::time::SystemTime::now();
    let mut closed = false;
    let mut failure: Option<String> = None;
    if !wait_pid(job.pid, 120_000) {
        failure = Some(
            "Mastering Reality did not close, so the update \
             was not installed."
                .into(),
        );
    } else {
        closed = true;
        // Silent NSIS install, elevated: the installer writes
        // to Program Files / Common Files\VST3. SW_HIDE keeps
        // it console-free; the UAC prompt itself is visible.
        log(job, &format!(
            "spawn app=MasteringReality context=update-installer \
             exe={} flags=runas+SW_HIDE args=[/S] parent_pid={} \
             elevation=requested",
            base(&job.installer),
            std::process::id()));
        match shell_execute_wait("runas", &job.installer, "/S", 0) {
            Err(code) => {
                log(job, &format!(
                    "elevation outcome: installer not started, \
                     win32_error={code} [{}]",
                    classify(code)));
                failure = Some(if code == 1223 {
                    "The administrator prompt was declined, so \
                     the update was not installed."
                        .into()
                } else {
                    format!(
                        "The installer could not start \
                         (Windows error {code}: {}).",
                        classify(code))
                });
            }
            Ok(code) => {
                log(job, &format!(
                    "spawn exit app=MasteringReality \
                     context=update-installer exe={} \
                     exit_code={code} elevation=granted",
                    base(&job.installer)));
                if code != 0 {
                    failure = Some(format!(
                        "The installer exited with code {code}."
                    ));
                } else if !Path::new(&job.relaunch).exists() {
                    log(job, "defender-relevant: installer \
                              finished but the standalone exe is \
                              missing (quarantine-suspected)");
                    failure = Some(
                        "The installer finished but the app was \
                         not found to reopen."
                            .into(),
                    );
                } else {
                    // Landed proof: the exe was rewritten by
                    // this install (mtime not older than the
                    // helper start, allowing clock slack).
                    let fresh = std::fs::metadata(&job.relaunch)
                        .and_then(|m| m.modified())
                        .map(|t| {
                            t + std::time::Duration::from_secs(120)
                                >= started
                        })
                        .unwrap_or(false);
                    if !fresh {
                        failure = Some(
                            "Could not confirm the installer \
                             replaced the app."
                                .into(),
                        );
                    }
                }
            }
        }
    }
    match &failure {
        None => {
            write_state(&state, "installed-fingerprint.txt",
                        &job.fingerprint);
            for name in ["pending-fingerprint.txt",
                         "staged-update.txt",
                         "update-failure.txt",
                         "update-backoff.txt",
                         "rolled-back-fingerprint.txt"] {
                let _ = std::fs::remove_file(state.join(name));
            }
            log(job, "update landed: installed fingerprint \
                      recorded, guards cleared");
        }
        Some(msg) => {
            let note = format!(
                "Automatic update did not finish: {msg} Close \
                 your DAW (the VST3 may be in use), then use \
                 Reinstall / patch or Manual to download it \
                 yourself: {}",
                job.release_url);
            write_state(&state, "update-failure.txt", &note);
            let until = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() + 86_400)
                .unwrap_or(0);
            write_state(&state, "update-backoff.txt",
                        &format!("{}\n{until}", job.fingerprint));
            log(job, &format!(
                "update failed: {msg} (failure note + 1-day \
                 backoff recorded)"));
        }
    }
    if closed {
        relaunch(job, &job.relaunch);
    }
}

/// Registry PendingVST3 record (HKLM\Software\MasteringReality)
/// through advapi32 directly — no reg.exe child.
#[cfg(windows)]
fn registry_set_pending(target: Option<&str>) {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            key: *mut std::ffi::c_void,
            sub: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            sa: *mut std::ffi::c_void,
            result: *mut *mut std::ffi::c_void,
            disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            key: *mut std::ffi::c_void,
            name: *const u16,
            reserved: u32,
            ty: u32,
            data: *const u8,
            len: u32,
        ) -> i32;
        fn RegDeleteValueW(
            key: *mut std::ffi::c_void,
            name: *const u16,
        ) -> i32;
        fn RegCloseKey(key: *mut std::ffi::c_void) -> i32;
    }
    const HKLM: *mut std::ffi::c_void =
        0x8000_0002usize as *mut std::ffi::c_void;
    let wide = |s: &str| -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    };
    unsafe {
        let sub = wide(r"Software\MasteringReality");
        let mut key: *mut std::ffi::c_void = std::ptr::null_mut();
        // KEY_SET_VALUE
        if RegCreateKeyExW(HKLM, sub.as_ptr(), 0,
                           std::ptr::null(), 0, 0x0002,
                           std::ptr::null_mut(), &mut key,
                           std::ptr::null_mut()) != 0
        {
            return;
        }
        let name = wide("PendingVST3");
        match target {
            Some(value) => {
                let data = wide(value);
                RegSetValueExW(key, name.as_ptr(), 0, 1,
                               data.as_ptr() as *const u8,
                               (data.len() * 2) as u32);
            }
            None => {
                RegDeleteValueW(key, name.as_ptr());
            }
        }
        RegCloseKey(key);
    }
}
#[cfg(not(windows))]
fn registry_set_pending(_target: Option<&str>) {}

fn file_locked(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => false,
        Err(e) => matches!(e.raw_os_error(), Some(32) | Some(33)),
    }
}

/// Wait for the DAW to release the VST3, then copy the staged
/// file in and clear the pending record. Polls every 30 s for
/// up to 7 days; an hourly heartbeat line proves it is alive
/// without flooding the log.
fn run_waiter(pending: &Path, target: &Path, log_path: &Path) {
    log_to(log_path, &format!(
        "helper start: app=MasteringReality \
         context=pending-vst3-waiter exe={HELPER_NAME} pid={} \
         flags=SW_HIDE parent_pid=unknown",
        std::process::id()));
    let deadline = std::time::Instant::now()
        + std::time::Duration::from_secs(7 * 24 * 3600);
    let mut last_heartbeat = std::time::Instant::now();
    loop {
        if !pending.exists() {
            log_to(log_path, &format!(
                "helper exit: context=pending-vst3-waiter \
                 pid={} exit_code=0 (nothing pending)",
                std::process::id()));
            return;
        }
        if !file_locked(target) {
            let attempt = (|| -> std::io::Result<()> {
                if let Some(dir) = target.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::copy(pending, target)?;
                std::fs::remove_file(pending)?;
                Ok(())
            })();
            match attempt {
                Ok(()) => {
                    registry_set_pending(None);
                    log_to(log_path, "Pending VST3 swap completed.");
                    log_to(log_path, &format!(
                        "helper exit: context=pending-vst3-waiter \
                         pid={} exit_code=0",
                        std::process::id()));
                    return;
                }
                Err(e) => log_to(log_path, &format!(
                    "Pending VST3 swap attempt failed: {e} [{}]",
                    classify(e.raw_os_error().unwrap_or(-1)))),
            }
        }
        if std::time::Instant::now() >= deadline {
            log_to(log_path, "Pending VST3 swap waiter timed \
                              out; the standalone will retry.");
            log_to(log_path, &format!(
                "helper exit: context=pending-vst3-waiter \
                 pid={} exit_code=timeout",
                std::process::id()));
            return;
        }
        if last_heartbeat.elapsed()
            >= std::time::Duration::from_secs(3600)
        {
            last_heartbeat = std::time::Instant::now();
            log_to(log_path, "heartbeat context=pending-vst3-waiter \
                              waiting for the DAW to close");
        }
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}

/// Elevated half of the files rollback: copy the backed-up
/// standalone back, restore the VST3 (staged through the
/// pending waiter when a DAW has it loaded — never swapped
/// under the DAW).
fn run_rollback_inner(job: &Job) -> i32 {
    let backup = PathBuf::from(&job.backup_dir);
    let standalone_dest = PathBuf::from(&job.standalone_dest);
    let install_dir = standalone_dest
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let pending_dir = install_dir.join("pending-vst3");
    let result = (|| -> Result<(), String> {
        std::fs::copy(backup.join("MasteringReality.exe"),
                      &standalone_dest)
            .map_err(|e| format!("standalone restore: {e}"))?;
        if !job.vst3_dest.is_empty() {
            let vst3_dest = PathBuf::from(&job.vst3_dest);
            let backup_vst3 = backup.join("MasteringReality.vst3");
            if file_locked(&vst3_dest) {
                std::fs::create_dir_all(&pending_dir)
                    .map_err(|e| e.to_string())?;
                std::fs::copy(&backup_vst3,
                              pending_dir.join("MasteringReality.vst3"))
                    .map_err(|e| e.to_string())?;
                registry_set_pending(Some(&job.vst3_dest));
                // Waiter runs from a copy in pending-vst3 so a
                // later installer replacing the cache helper
                // cannot disturb it.
                let waiter_exe = pending_dir.join(HELPER_NAME);
                if let Ok(me) = std::env::current_exe() {
                    let _ = std::fs::copy(&me, &waiter_exe);
                }
                let waiter_log =
                    pending_dir.join("pending-vst3.log");
                // Detached spawn (elevation inherited from
                // this inner helper); never waited on — the
                // waiter may poll for days.
                let mut waiter = std::process::Command::new(&waiter_exe);
                waiter.args([
                    "--pending-vst3-waiter",
                    &pending_dir.join("MasteringReality.vst3")
                        .to_string_lossy(),
                    &job.vst3_dest,
                    &waiter_log.to_string_lossy(),
                ])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    waiter.creation_flags(0x0800_0000 | 0x0000_0008);
                }
                match waiter.spawn() {
                    Ok(child) => log(job, &format!(
                        "spawn context=pending-vst3-waiter \
                         exe=MasteringRealityUpdateHelper.exe \
                         pid={} flags=CREATE_NO_WINDOW|DETACHED \
                         (elevated, inherited)", child.id())),
                    Err(e) => log(job, &format!(
                        "pending-vst3 waiter spawn failed: {e} [{}]",
                        classify(e.raw_os_error().unwrap_or(-1)))),
                }
                log(job, "persistence: pending VST3 swap staged \
                          (DAW has the plugin loaded)");
            } else {
                if let Some(dir) = vst3_dest.parent() {
                    std::fs::create_dir_all(dir)
                        .map_err(|e| e.to_string())?;
                }
                std::fs::copy(&backup_vst3, &vst3_dest)
                    .map_err(|e| e.to_string())?;
                registry_set_pending(None);
                log(job, "persistence: VST3 restored directly, \
                          pending record cleared");
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            log(job, "rollback-inner restored the previous build");
            0
        }
        Err(e) => {
            log(job, &format!("rollback-inner failed: {e}"));
            1
        }
    }
}

fn run_rollback(job: &Job, job_path: &Path) {
    let state = PathBuf::from(&job.state_dir);
    let mut closed = false;
    let mut failure: Option<String> = None;
    if !wait_pid(job.pid, 120_000) {
        failure = Some(
            "Mastering Reality did not close, so the rollback \
             was not restored."
                .into(),
        );
    } else {
        closed = true;
        // One UAC prompt, like the installer: this same helper
        // re-runs elevated in rollback-inner mode.
        let me = std::env::current_exe()
            .unwrap_or_else(|_| PathBuf::from(HELPER_NAME));
        let params = format!(
            "--rollback-inner \"{}\"",
            job_path.display());
        log(job, &format!(
            "spawn app=MasteringReality context=rollback-inner \
             exe={HELPER_NAME} flags=runas+SW_HIDE \
             parent_pid={} elevation=requested",
            std::process::id()));
        match shell_execute_wait(
            "runas",
            &me.to_string_lossy(),
            &params,
            0,
        ) {
            Err(code) => {
                log(job, &format!(
                    "elevation outcome: rollback-inner not \
                     started, win32_error={code} [{}]",
                    classify(code)));
                failure = Some(if code == 1223 {
                    "The administrator prompt was declined, so \
                     the rollback was not restored."
                        .into()
                } else {
                    format!(
                        "The rollback helper could not start \
                         (Windows error {code}).")
                });
            }
            Ok(0) => {
                log(job, "spawn exit context=rollback-inner \
                          exit_code=0 elevation=granted");
                if job.restored_fingerprint.is_empty() {
                    let _ = std::fs::remove_file(
                        state.join("installed-fingerprint.txt"));
                } else {
                    write_state(&state,
                                "installed-fingerprint.txt",
                                &job.restored_fingerprint);
                }
                for name in ["pending-fingerprint.txt",
                             "staged-update.txt"] {
                    let _ = std::fs::remove_file(state.join(name));
                }
                let _ = std::fs::remove_dir_all(&job.backup_dir);
                log(job, "rollback landed: previous build \
                          restored, fingerprint recorded");
            }
            Ok(code) => {
                log(job, &format!(
                    "spawn exit context=rollback-inner \
                     exit_code={code}"));
                failure = Some(
                    "The rollback copy could not be restored."
                        .into(),
                );
            }
        }
    }
    if let Some(msg) = &failure {
        let note = format!(
            "The patched build crashed on its first launch and \
             the rollback did not finish: {msg} Use Reinstall \
             / patch or Manual to download it yourself: {}",
            job.release_url);
        write_state(&state, "update-failure.txt", &note);
        log(job, &format!("rollback failed: {msg}"));
    }
    if closed {
        relaunch(job, &job.standalone_dest);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // Installer / backstop waiter mode: plain path arguments,
    // no job file.
    if args.get(1).map(|s| s.as_str())
        == Some("--pending-vst3-waiter")
    {
        if let (Some(pending), Some(target), Some(log)) =
            (args.get(2), args.get(3), args.get(4))
        {
            let log_path = PathBuf::from(log);
            install_panic_log(&log_path);
            run_waiter(Path::new(pending), Path::new(target),
                       &log_path);
        }
        return;
    }
    let inner = args.get(1).map(|s| s.as_str())
        == Some("--rollback-inner");
    let Some(job_path) = args.get(if inner { 2 } else { 1 }) else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(job_path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
    else {
        return;
    };
    let get = |k: &str| {
        value.get(k).and_then(|v| v.as_str())
            .unwrap_or("").to_string()
    };
    let mut job = Job {
        mode: get("mode"),
        pid: value.get("pid").and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        installer: get("installer"),
        relaunch: get("relaunch"),
        state_dir: get("state_dir"),
        fingerprint: get("fingerprint"),
        release_url: get("release_url"),
        backup_dir: get("backup_dir"),
        standalone_dest: get("standalone_dest"),
        vst3_dest: get("vst3_dest"),
        restored_fingerprint: get("restored_fingerprint"),
        log: get("log"),
    };
    if inner {
        job.mode = "rollback-inner".into();
    }
    install_panic_log(Path::new(&job.log));
    log(&job, &format!(
        "helper start: app=MasteringReality context={} \
         exe={HELPER_NAME} pid={} flags=SW_HIDE parent_pid={} \
         version={}",
        job.mode,
        std::process::id(),
        job.pid,
        env!("CARGO_PKG_VERSION")));
    let code = match job.mode.as_str() {
        "update" => {
            run_update(&job);
            0
        }
        "rollback" => {
            run_rollback(&job, Path::new(job_path));
            0
        }
        "rollback-inner" => run_rollback_inner(&job),
        other => {
            log(&job, &format!("unknown helper mode {other}"));
            1
        }
    };
    log(&job, &format!(
        "helper exit: app=MasteringReality context={} \
         exe={HELPER_NAME} pid={} exit_code={code}",
        job.mode,
        std::process::id()));
    if !inner {
        let _ = std::fs::remove_file(job_path);
    }
    std::process::exit(code);
}

/// Panic disk log: a helper crash lands in the same bounded
/// log the app folds into diagnostics, never silently.
fn install_panic_log(path: &Path) {
    let path = path.to_path_buf();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| {
                info.payload()
                    .downcast_ref::<String>()
                    .cloned()
            })
            .unwrap_or_else(|| "unknown panic".into());
        log_to(&path, &format!(
            "panic: {msg} (helper pid={})",
            std::process::id()));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_names_defender_outcomes() {
        assert!(classify(226).contains("quarantined"));
        assert!(classify(225).contains("antivirus"));
        assert!(classify(1223).contains("uac-cancelled"));
        assert!(classify(5).contains("block suspected"));
        assert!(classify(2).contains("quarantine-suspected"));
    }

    #[test]
    fn waiter_exits_when_nothing_pending() {
        let dir = std::env::temp_dir().join(format!(
            "mr-helper-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        run_waiter(&dir.join("MasteringReality.vst3"),
                   &dir.join("target.vst3"),
                   &dir.join("pending-vst3.log"));
        let text = std::fs::read_to_string(
            dir.join("pending-vst3.log")).unwrap();
        assert!(text.contains("nothing pending"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
