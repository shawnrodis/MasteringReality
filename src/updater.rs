//! Standalone updater (GitHub releases) + screenshot saving.
//! Standing feature set: update check on every opening, Reinstall /
//! patch next to Check for updates (refuses older), screenshot to the
//! real Downloads folder with a stable filename.

use std::path::PathBuf;

pub const REPO: &str = "shawnrodis/MasteringReality";

pub struct ReleaseInfo {
    pub version: String,
    pub installer_url: String,
}

pub fn fetch_latest() -> Result<ReleaseInfo, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let resp = ureq::get(&url)
        .set("User-Agent", "MasteringReality")
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let json: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    let mut installer_url = String::new();
    if let Some(assets) = json["assets"].as_array() {
        for a in assets {
            if let Some(name) = a["name"].as_str() {
                if name.ends_with(".exe") {
                    installer_url = a["browser_download_url"].as_str().unwrap_or("").to_string();
                }
            }
        }
    }
    if tag.is_empty() || installer_url.is_empty() {
        return Err("no installer asset in latest release".into());
    }
    Ok(ReleaseInfo { version: tag, installer_url })
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u32> {
        v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parse(candidate), parse(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y { return x > y; }
    }
    false
}

/// Download the installer to temp and launch it. Caller exits after.
pub fn download_and_launch(info: &ReleaseInfo) -> Result<(), String> {
    let resp = ureq::get(&info.installer_url)
        .set("User-Agent", "MasteringReality")
        .call()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    use std::io::Read;
    resp.into_reader().take(200_000_000).read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() < 100_000 || &bytes[0..2] != b"MZ" {
        return Err("downloaded installer looks invalid".into());
    }
    let path = std::env::temp_dir().join(format!("MasteringReality-Setup-{}.exe", info.version));
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    launch_elevated(&path)
}

/// Launch the installer elevated: it installs to Program Files /
/// Common Files\\VST3, so a plain spawn fails with os error 740
/// ("requires elevation"). PowerShell Start-Process -Verb RunAs
/// raises the UAC prompt; declining it makes PowerShell exit
/// non-zero, which we report plainly.
fn launch_elevated(path: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let quoted = format!("'{}'", path.display().to_string().replace('\'', "''"));
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command",
                   &format!("Start-Process -FilePath {quoted} -Verb RunAs")])
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err("installer was not launched — the Windows permission (UAC) prompt was declined.".into())
        }
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(path).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// The real Downloads folder (registry-resolved on Windows, since it
/// may be redirected), falling back to the profile default.
pub fn downloads_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(out) = std::process::Command::new("reg")
            .args(["query",
                   r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
                   "/v", "{374DE290-123F-4565-9164-39C4925E467B}"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if line.contains("REG_") {
                    if let Some(idx) = line.rfind("    ") {
                        let raw = line[idx..].trim();
                        let expanded = expand_env(raw);
                        if !expanded.is_empty() {
                            return PathBuf::from(expanded);
                        }
                    }
                }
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
