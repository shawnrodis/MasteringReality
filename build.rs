// Embed the app icon into the Windows binaries (standalone exe shows
// in Windows search / taskbar / shortcuts; VST3 dll gets it too).
// embed-resource drives rc.exe/windres and links the .res directly;
// CI verifies the .rsrc section exists in the built exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/app.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
