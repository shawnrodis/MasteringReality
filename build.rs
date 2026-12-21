// Embed the app icon into the Windows binaries (standalone exe shows
// in Windows search / taskbar / shortcuts; VST3 dll gets it too).
// embed-resource drives rc.exe/windres and links the .res directly;
// CI verifies the .rsrc section exists in the built exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // compile_for_everything: plain compile() only links binaries,
        // so the VST3 cdylib would ship without the icon.
        embed_resource::compile_for_everything("assets/app.rc", embed_resource::NONE);
    }
}
