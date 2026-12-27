// Embed the app icon into the Windows binaries (standalone exe shows
// in Windows search / taskbar / shortcuts; VST3 dll gets it too).
// embed-resource drives rc.exe/windres and links the .res directly;
// CI verifies the .rsrc section exists in the built exe.
fn main() {
    // Build stamp for the diagnostics log / crash reports: the
    // short commit this binary was built from ("unknown" when
    // git is unavailable, e.g. a source tarball).
    println!("cargo:rerun-if-changed=.git/HEAD");
    let build = std::process::Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output().ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=MR_BUILD={build}");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // compile_for_everything: plain compile() only links binaries,
        // so the VST3 cdylib would ship without the icon.
        embed_resource::compile_for_everything("assets/app.rc", embed_resource::NONE);
    }
}
