// No console window hanging around in release builds; panics go to a log file.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mastering_reality::MasteringReality;
use nih_plug::prelude::*;

/// The standalone window is created by nih-plug/baseview with a null
/// window-class icon, so the title bar shows Windows' generic icon even
/// though the fractured-planet icon is embedded in the exe. Once the
/// window exists, set its small/big icons from that embedded resource
/// (resource id 1, see assets/app.rc).
#[cfg(windows)]
fn set_window_icon() {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn LoadIconW(instance: *mut c_void, name: *const u16) -> *mut c_void;
        fn SendMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
        fn SetClassLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;
    const GCLP_HICON: i32 = -14;
    const GCLP_HICONSM: i32 = -34;
    std::thread::spawn(|| unsafe {
        let title: Vec<u16> = "Mastering Reality\0".encode_utf16().collect();
        let icon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as *const u16);
        if icon.is_null() {
            return;
        }
        // Poll briefly: the window appears after audio/editor init, and
        // re-apply a few times in case it is recreated during startup.
        let mut applied = 0;
        for _ in 0..120 {
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if !hwnd.is_null() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == std::process::id() {
                    SendMessageW(hwnd, WM_SETICON, ICON_SMALL, icon as isize);
                    SendMessageW(hwnd, WM_SETICON, ICON_BIG, icon as isize);
                    SetClassLongPtrW(hwnd, GCLP_HICON, icon as isize);
                    SetClassLongPtrW(hwnd, GCLP_HICONSM, icon as isize);
                    applied += 1;
                    if applied >= 5 {
                        return;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    });
}

fn main() {
    std::env::set_var("MASTERING_REALITY_STANDALONE", "1");
    std::panic::set_hook(Box::new(|info| {
        let dir = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| {
                    std::path::PathBuf::from(h)
                        .join("Library/Application Support")
                })
            })
            .unwrap_or_else(std::env::temp_dir)
            .join("MasteringReality");
        let _ = std::fs::create_dir_all(&dir);
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
            .open(dir.join("standalone.log")) {
            let _ = writeln!(f, "panic: {info}");
        }
        mastering_reality::diag::error(format!("panic: {info}"));
        mastering_reality::diag::flush_force();
    }));
    // WASAPI shared mode delivers its device period (e.g. 1056 samples),
    // which panics nih-plug's CPAL backend when it exceeds the configured
    // 512-sample period. Default to 2048 unless the user set a period.
    let mut args: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    if !args.iter().any(|a| a == "-p" || a == "--period-size" || a.starts_with("--period-size=")) {
        args.push("--period-size".into());
        args.push("2048".into());
    }
    // Crash-on-first-launch rollback: if the last update
    // never reached the editor, roll back before starting
    // audio/editor again and exit for the install helper.
    if mastering_reality::first_launch_guard() {
        return;
    }
    #[cfg(windows)]
    set_window_icon();
    nih_export_standalone_with_args::<MasteringReality, _>(args);
}
