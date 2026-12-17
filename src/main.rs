// No console window hanging around in release builds; panics go to a log file.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mastering_reality::MasteringReality;
use nih_plug::prelude::*;

fn main() {
    std::env::set_var("MASTERING_REALITY_STANDALONE", "1");
    std::panic::set_hook(Box::new(|info| {
        let dir = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("MasteringReality");
        let _ = std::fs::create_dir_all(&dir);
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true)
            .open(dir.join("standalone.log")) {
            let _ = writeln!(f, "panic: {info}");
        }
    }));
    // WASAPI shared mode delivers its device period (e.g. 1056 samples),
    // which panics nih-plug's CPAL backend when it exceeds the configured
    // 512-sample period. Default to 2048 unless the user set a period.
    let mut args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "-p" || a == "--period-size" || a.starts_with("--period-size=")) {
        args.push("--period-size".into());
        args.push("2048".into());
    }
    nih_export_standalone_with_args::<MasteringReality, _>(args);
}
