//! Preset system: factory presets for all major genres plus user
//! presets saved as JSON in Documents/Mastering Reality/Presets.
//! Values are plain parameter values keyed by parameter id; applying
//! a preset first resets every parameter to its default, then sets
//! the preset's values (room corrector included — it's Shawn's room).

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Preset {
    pub name: String,
    pub genre: String,
    pub factory: bool,
    pub values: BTreeMap<String, f32>,
    pub bools: BTreeMap<String, bool>,
}

fn p(genre: &str, name: &str, values: &[(&str, f32)]) -> Preset {
    Preset {
        name: name.to_string(),
        genre: genre.to_string(),
        factory: true,
        values: values.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        bools: BTreeMap::new(),
    }
}

/// Factory library, aligned with well-published mastering guidance
/// (iZotope mastering guides, Mastering The Mix, Bobby Owsinski's
/// mastering handbook, genre conventions): classical/jazz/cinematic
/// minimal compression + extra true-peak headroom; EDM/hip-hop firm
/// low-band control (keep sub mono-compatible in the mix); metal
/// tight lows + high-mid presence; podcast speech presence +
/// controlled dynamics (podcast convention is -16 LUFS mono; kept
/// at -14 per Shawn's all-presets rule). All presets -14 LUFS.
pub fn factory_presets() -> Vec<Preset> {
    vec![
        p("General", "Default / Flat", &[]),
        p("General", "Spotify Ready", &[
            ("target_lufs", -14.0), ("ceiling", -1.0),
            ("mb1_thr", -18.0), ("mb2_thr", -18.0), ("mb3_thr", -18.0), ("mb4_thr", -18.0),
            ("bus_thr", -16.0), ("bus_ratio", 2.0), ("clip_drive", 0.5),
        ]),
        p("Metal", "Metal — Tight & Clean", &[
            ("hpf_freq", 35.0), ("eq1", -1.0), ("eq3", 0.5), ("eq6", 1.0), ("eq8", 0.5),
            ("mb1_thr", -16.0), ("mb1_ratio", 3.0), ("mb2_thr", -17.0), ("mb2_ratio", 2.5),
            ("mb3_thr", -18.0), ("mb3_ratio", 2.0), ("mb4_thr", -19.0), ("mb4_ratio", 2.0),
            ("bus_thr", -15.0), ("bus_ratio", 2.5), ("bus_attack", 20.0), ("bus_release", 150.0),
            ("clip_drive", 1.5), ("target_lufs", -14.0),
        ]),
        p("Metal", "Deathcore — Crushing", &[
            ("hpf_freq", 32.0), ("eq1", 1.0), ("eq2", 0.5), ("eq5", -0.5), ("eq6", 1.5), ("eq7", 1.0),
            ("mb1_thr", -14.0), ("mb1_ratio", 4.0), ("mb2_thr", -15.0), ("mb2_ratio", 3.0),
            ("mb3_thr", -16.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -13.0), ("bus_ratio", 3.0), ("bus_attack", 12.0), ("bus_release", 120.0),
            ("clip_drive", 3.0), ("target_lufs", -14.0),
        ]),
        p("Metal", "Progressive Metal — Dynamic & Detailed", &[
            ("hpf_freq", 30.0), ("eq3", 0.5), ("eq5", 0.5), ("eq7", 1.0), ("eq8", 1.0),
            ("mb1_thr", -19.0), ("mb1_ratio", 2.2), ("mb2_thr", -19.0), ("mb2_ratio", 2.0),
            ("mb3_thr", -20.0), ("mb3_ratio", 1.8), ("mb4_thr", -21.0), ("mb4_ratio", 1.6),
            ("bus_thr", -17.0), ("bus_ratio", 1.8), ("bus_attack", 35.0), ("bus_release", 220.0),
            ("clip_drive", 0.5), ("target_lufs", -14.0),
        ]),
        p("Metal", "Slam — Huge & Scooped", &[
            ("hpf_freq", 28.0), ("eq1", 2.5), ("eq2", 1.5), ("eq4", -2.0), ("eq5", -1.5), ("eq7", 1.0),
            ("mb1_thr", -12.0), ("mb1_ratio", 4.5), ("mb2_thr", -14.0), ("mb2_ratio", 3.5),
            ("mb3_thr", -16.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -12.0), ("bus_ratio", 3.5), ("bus_attack", 15.0), ("bus_release", 180.0),
            ("clip_drive", 3.0), ("target_lufs", -14.0),
        ]),
        p("Metal", "Death Metal — Old School Brutal", &[
            ("hpf_freq", 34.0), ("eq2", 1.0), ("eq4", -1.0), ("eq6", 1.0), ("eq7", 0.5),
            ("mb1_thr", -15.0), ("mb1_ratio", 3.5), ("mb2_thr", -16.0), ("mb2_ratio", 3.0),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -19.0), ("mb4_ratio", 2.0),
            ("bus_thr", -14.0), ("bus_ratio", 3.0), ("bus_attack", 15.0), ("bus_release", 140.0),
            ("clip_drive", 2.5), ("target_lufs", -14.0),
        ]),
        p("Metal", "Technical Death Metal — Surgical", &[
            ("hpf_freq", 38.0), ("eq1", -1.5), ("eq3", 1.0), ("eq4", 1.0), ("eq6", 0.5), ("eq8", 0.5),
            ("mb1_thr", -15.0), ("mb1_ratio", 3.5), ("mb2_thr", -16.0), ("mb2_ratio", 2.8),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.2), ("mb4_thr", -19.0), ("mb4_ratio", 1.8),
            ("bus_thr", -15.0), ("bus_ratio", 2.2), ("bus_attack", 18.0), ("bus_release", 130.0),
            ("clip_drive", 1.2), ("target_lufs", -14.0),
        ]),
        p("Metal", "Thrash — Fast & Aggressive", &[
            ("hpf_freq", 40.0), ("eq1", -1.0), ("eq4", 1.0), ("eq6", 1.5), ("eq7", 1.0),
            ("mb1_thr", -16.0), ("mb1_ratio", 3.0), ("mb2_thr", -16.0), ("mb2_ratio", 2.5),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -14.0), ("bus_ratio", 2.8), ("bus_attack", 10.0), ("bus_release", 110.0),
            ("clip_drive", 2.0), ("target_lufs", -14.0),
        ]),
        p("Metal", "Black Metal — Raw & Cold", &[
            ("hpf_freq", 45.0), ("eq1", -2.0), ("eq2", -1.0), ("eq6", 1.0), ("eq7", 2.0), ("eq8", 1.5),
            ("mb1_thr", -20.0), ("mb1_ratio", 2.0), ("mb2_thr", -20.0), ("mb2_ratio", 1.8),
            ("mb3_thr", -19.0), ("mb3_ratio", 1.8), ("mb4_thr", -20.0), ("mb4_ratio", 1.5),
            ("bus_thr", -18.0), ("bus_ratio", 1.6), ("bus_attack", 25.0), ("bus_release", 180.0),
            ("clip_drive", 0.8), ("target_lufs", -14.0),
        ]),
        p("Metal", "Doom / Sludge — Massive & Slow", &[
            ("hpf_freq", 24.0), ("eq1", 2.0), ("eq2", 1.5), ("eq7", -1.0), ("eq8", -1.5),
            ("mb1_thr", -17.0), ("mb1_ratio", 2.5), ("mb2_thr", -18.0), ("mb2_ratio", 2.0),
            ("mb3_thr", -20.0), ("mb3_ratio", 1.8), ("mb4_thr", -22.0), ("mb4_ratio", 1.5),
            ("bus_thr", -16.0), ("bus_ratio", 1.8), ("bus_attack", 45.0), ("bus_release", 320.0),
            ("clip_drive", 1.5), ("target_lufs", -14.0),
        ]),
        p("Metal", "Metalcore — Modern & Polished", &[
            ("hpf_freq", 34.0), ("eq1", 0.5), ("eq4", 0.5), ("eq6", 1.0), ("eq8", 1.0),
            ("mb1_thr", -15.0), ("mb1_ratio", 3.5), ("mb2_thr", -16.0), ("mb2_ratio", 2.8),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -14.0), ("bus_ratio", 2.8), ("bus_attack", 15.0), ("bus_release", 140.0),
            ("clip_drive", 2.0), ("target_lufs", -14.0),
        ]),
        p("Metal", "Djent — Tight & Gated", &[
            ("hpf_freq", 42.0), ("eq1", -1.5), ("eq3", 1.5), ("eq4", 1.5), ("eq6", 0.5),
            ("mb1_thr", -14.0), ("mb1_ratio", 4.0), ("mb2_thr", -15.0), ("mb2_ratio", 3.0),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.2), ("mb4_thr", -19.0), ("mb4_ratio", 1.8),
            ("bus_thr", -14.0), ("bus_ratio", 2.5), ("bus_attack", 12.0), ("bus_release", 110.0),
            ("clip_drive", 1.8), ("target_lufs", -14.0),
        ]),
        p("Metal", "Groove Metal — Bouncy & Thick", &[
            ("hpf_freq", 32.0), ("eq1", 1.0), ("eq2", 1.0), ("eq4", -0.5), ("eq6", 0.5),
            ("mb1_thr", -15.0), ("mb1_ratio", 3.5), ("mb2_thr", -16.0), ("mb2_ratio", 2.8),
            ("mb3_thr", -18.0), ("mb3_ratio", 2.2), ("mb4_thr", -19.0), ("mb4_ratio", 2.0),
            ("bus_thr", -14.0), ("bus_ratio", 2.8), ("bus_attack", 20.0), ("bus_release", 170.0),
            ("clip_drive", 2.2), ("target_lufs", -14.0),
        ]),
        p("Metal", "Power Metal — Bright & Epic", &[
            ("hpf_freq", 30.0), ("eq4", 0.5), ("eq6", 1.0), ("eq7", 1.5), ("eq8", 1.5),
            ("mb1_thr", -18.0), ("mb1_ratio", 2.5), ("mb2_thr", -18.0), ("mb2_ratio", 2.2),
            ("mb3_thr", -19.0), ("mb3_ratio", 2.0), ("mb4_thr", -20.0), ("mb4_ratio", 1.8),
            ("bus_thr", -16.0), ("bus_ratio", 2.0), ("bus_attack", 25.0), ("bus_release", 200.0),
            ("clip_drive", 0.8), ("target_lufs", -14.0),
        ]),
        p("Metal", "Symphonic Metal — Wide & Grand", &[
            ("hpf_freq", 26.0), ("eq1", 0.5), ("eq5", 0.5), ("eq7", 1.0), ("eq8", 1.0),
            ("mb1_thr", -19.0), ("mb1_ratio", 2.2), ("mb2_thr", -20.0), ("mb2_ratio", 2.0),
            ("mb3_thr", -20.0), ("mb3_ratio", 1.8), ("mb4_thr", -21.0), ("mb4_ratio", 1.6),
            ("bus_thr", -17.0), ("bus_ratio", 1.8), ("bus_attack", 35.0), ("bus_release", 260.0),
            ("clip_drive", 0.5), ("target_lufs", -14.0),
        ]),
        p("Metal", "Nu Metal — Bouncy & Scooped", &[
            ("hpf_freq", 30.0), ("eq1", 1.5), ("eq2", 1.0), ("eq4", -1.5), ("eq6", 1.0),
            ("mb1_thr", -14.0), ("mb1_ratio", 4.0), ("mb2_thr", -15.0), ("mb2_ratio", 3.0),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -13.0), ("bus_ratio", 3.0), ("bus_attack", 18.0), ("bus_release", 160.0),
            ("clip_drive", 2.5), ("target_lufs", -14.0),
        ]),
        p("Hardcore", "Hardcore — Raw & Punchy", &[
            ("hpf_freq", 40.0), ("eq3", 1.0), ("eq5", 1.0), ("eq6", 0.5),
            ("mb1_thr", -16.0), ("mb1_ratio", 3.0), ("mb2_thr", -16.0), ("mb2_ratio", 2.8),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -13.0), ("bus_ratio", 3.2), ("bus_attack", 8.0), ("bus_release", 100.0),
            ("clip_drive", 2.5), ("target_lufs", -14.0),
        ]),
        p("Rock", "Rock — Punchy", &[
            ("hpf_freq", 30.0), ("eq2", 0.5), ("eq4", 0.5), ("eq6", 1.0), ("eq8", 1.0),
            ("mb1_thr", -17.0), ("mb1_ratio", 2.5), ("mb2_thr", -18.0), ("mb2_ratio", 2.0),
            ("mb3_thr", -18.0), ("mb3_ratio", 2.0), ("mb4_thr", -20.0), ("mb4_ratio", 1.8),
            ("bus_thr", -15.0), ("bus_ratio", 2.5), ("bus_attack", 25.0), ("bus_release", 180.0),
            ("clip_drive", 1.0), ("target_lufs", -14.0),
        ]),
        p("Pop", "Pop — Bright & Loud", &[
            ("hpf_freq", 28.0), ("eq1", 0.5), ("eq3", -0.5), ("eq5", 0.5), ("eq7", 1.5), ("eq8", 1.5),
            ("mb1_thr", -16.0), ("mb1_ratio", 3.0), ("mb2_thr", -17.0), ("mb2_ratio", 2.5),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -14.0), ("bus_ratio", 2.5), ("bus_attack", 15.0), ("bus_release", 140.0),
            ("clip_drive", 1.5), ("target_lufs", -14.0),
        ]),
        p("Hip-Hop", "Hip-Hop — Heavy Low End", &[
            ("hpf_freq", 25.0), ("eq1", 2.0), ("eq2", 1.0), ("eq4", -0.5), ("eq7", 1.0),
            ("mb1_thr", -13.0), ("mb1_ratio", 4.0), ("mb2_thr", -16.0), ("mb2_ratio", 2.5),
            ("mb3_thr", -18.0), ("mb3_ratio", 2.0), ("mb4_thr", -19.0), ("mb4_ratio", 2.0),
            ("bus_thr", -14.0), ("bus_ratio", 3.0), ("bus_attack", 20.0), ("bus_release", 160.0),
            ("clip_drive", 2.5), ("target_lufs", -14.0),
        ]),
        p("EDM / Electronic", "EDM — Club Loud", &[
            ("hpf_freq", 26.0), ("eq1", 1.5), ("eq3", -1.0), ("eq6", 1.0), ("eq8", 1.5),
            ("mb1_thr", -12.0), ("mb1_ratio", 4.5), ("mb2_thr", -15.0), ("mb2_ratio", 3.0),
            ("mb3_thr", -16.0), ("mb3_ratio", 2.5), ("mb4_thr", -17.0), ("mb4_ratio", 2.5),
            ("bus_thr", -12.0), ("bus_ratio", 3.5), ("bus_attack", 10.0), ("bus_release", 110.0),
            ("clip_drive", 3.5), ("target_lufs", -14.0),
        ]),
        p("Country", "Country — Warm & Clear", &[
            ("hpf_freq", 30.0), ("eq2", 0.5), ("eq5", 0.5), ("eq7", 0.5),
            ("mb1_thr", -19.0), ("mb1_ratio", 2.0), ("mb2_thr", -19.0), ("mb2_ratio", 1.8),
            ("mb3_thr", -19.0), ("mb3_ratio", 1.8), ("mb4_thr", -21.0), ("mb4_ratio", 1.5),
            ("bus_thr", -17.0), ("bus_ratio", 1.8), ("bus_attack", 35.0), ("bus_release", 220.0),
            ("clip_drive", 0.3), ("target_lufs", -14.0),
        ]),
        p("Jazz", "Jazz — Natural Dynamics", &[
            ("hpf_freq", 25.0), ("eq7", 0.5),
            ("mb1_thr", -24.0), ("mb1_ratio", 1.5), ("mb2_thr", -24.0), ("mb2_ratio", 1.4),
            ("mb3_thr", -25.0), ("mb3_ratio", 1.4), ("mb4_thr", -26.0), ("mb4_ratio", 1.3),
            ("bus_thr", -22.0), ("bus_ratio", 1.4), ("bus_attack", 50.0), ("bus_release", 300.0),
            ("clip_drive", 0.0), ("target_lufs", -14.0), ("ceiling", -1.5),
        ]),
        p("Classical", "Classical — Minimal Touch", &[
            ("hpf_freq", 20.0),
            ("mb1_thr", -28.0), ("mb1_ratio", 1.3), ("mb2_thr", -28.0), ("mb2_ratio", 1.3),
            ("mb3_thr", -29.0), ("mb3_ratio", 1.2), ("mb4_thr", -30.0), ("mb4_ratio", 1.2),
            ("bus_thr", -26.0), ("bus_ratio", 1.2), ("bus_attack", 60.0), ("bus_release", 400.0),
            // Classical: extra true-peak headroom, dynamics first.
            ("clip_drive", 0.0), ("target_lufs", -14.0), ("ceiling", -2.0),
        ]),
        p("Acoustic / Folk", "Acoustic — Intimate", &[
            ("hpf_freq", 35.0), ("eq3", 0.5), ("eq5", 0.5), ("eq8", 0.5),
            ("mb1_thr", -21.0), ("mb1_ratio", 1.8), ("mb2_thr", -21.0), ("mb2_ratio", 1.6),
            ("mb3_thr", -22.0), ("mb3_ratio", 1.6), ("mb4_thr", -23.0), ("mb4_ratio", 1.5),
            ("bus_thr", -19.0), ("bus_ratio", 1.6), ("bus_attack", 40.0), ("bus_release", 260.0),
            ("clip_drive", 0.2), ("target_lufs", -14.0),
        ]),
        p("R&B / Soul", "R&B — Smooth & Deep", &[
            ("hpf_freq", 26.0), ("eq1", 1.5), ("eq2", 0.5), ("eq6", 0.5), ("eq8", 1.0),
            ("mb1_thr", -15.0), ("mb1_ratio", 3.5), ("mb2_thr", -17.0), ("mb2_ratio", 2.5),
            ("mb3_thr", -18.0), ("mb3_ratio", 2.0), ("mb4_thr", -20.0), ("mb4_ratio", 1.8),
            ("bus_thr", -15.0), ("bus_ratio", 2.2), ("bus_attack", 25.0), ("bus_release", 200.0),
            ("clip_drive", 1.0), ("target_lufs", -14.0),
        ]),
        p("Punk", "Punk — Raw & Fast", &[
            ("hpf_freq", 38.0), ("eq3", 1.0), ("eq5", 1.0), ("eq7", 0.5),
            ("mb1_thr", -16.0), ("mb1_ratio", 3.0), ("mb2_thr", -16.0), ("mb2_ratio", 2.5),
            ("mb3_thr", -17.0), ("mb3_ratio", 2.5), ("mb4_thr", -18.0), ("mb4_ratio", 2.0),
            ("bus_thr", -13.0), ("bus_ratio", 3.0), ("bus_attack", 8.0), ("bus_release", 100.0),
            ("clip_drive", 2.0), ("target_lufs", -14.0),
        ]),
        p("Indie", "Indie — Loose & Warm", &[
            ("hpf_freq", 32.0), ("eq2", 0.5), ("eq4", -0.5), ("eq8", -0.5),
            ("mb1_thr", -19.0), ("mb1_ratio", 2.0), ("mb2_thr", -20.0), ("mb2_ratio", 1.8),
            ("mb3_thr", -20.0), ("mb3_ratio", 1.8), ("mb4_thr", -22.0), ("mb4_ratio", 1.5),
            ("bus_thr", -17.0), ("bus_ratio", 1.8), ("bus_attack", 35.0), ("bus_release", 240.0),
            ("clip_drive", 0.8), ("target_lufs", -14.0),
        ]),
        p("Cinematic / Orchestral", "Cinematic — Wide & Deep", &[
            ("hpf_freq", 22.0), ("eq1", 1.0), ("eq8", 0.5),
            ("mb1_thr", -22.0), ("mb1_ratio", 1.8), ("mb2_thr", -23.0), ("mb2_ratio", 1.5),
            ("mb3_thr", -24.0), ("mb3_ratio", 1.5), ("mb4_thr", -25.0), ("mb4_ratio", 1.4),
            ("bus_thr", -21.0), ("bus_ratio", 1.5), ("bus_attack", 50.0), ("bus_release", 350.0),
            ("clip_drive", 0.0), ("target_lufs", -14.0), ("ceiling", -1.5),
        ]),
        p("Podcast / Spoken Word", "Podcast — Clear Voice", &[
            ("hpf_freq", 70.0), ("eq2", -1.0), ("eq4", 1.0), ("eq5", 2.0), ("eq6", 1.5), ("eq7", -0.5),
            ("mb1_thr", -20.0), ("mb1_ratio", 3.0), ("mb2_thr", -18.0), ("mb2_ratio", 3.0),
            ("mb3_thr", -17.0), ("mb3_ratio", 3.0), ("mb4_thr", -20.0), ("mb4_ratio", 2.5),
            ("bus_thr", -16.0), ("bus_ratio", 3.0), ("bus_attack", 10.0), ("bus_release", 150.0),
            ("clip_drive", 0.5), ("target_lufs", -14.0),
        ]),
    ]
}

/// Documents/Mastering Reality/Presets (per-user, standard location).
pub fn user_preset_dir() -> PathBuf {
    let docs = std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Documents"))
        .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join("Documents")))
        .unwrap_or_else(|_| PathBuf::from("."));
    docs.join("Mastering Reality").join("Presets")
}

pub fn list_user_presets() -> Vec<Preset> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(user_preset_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "json") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Some(mut preset) = parse_preset(&text) {
                        preset.factory = false;
                        preset.genre = "User".to_string();
                        out.push(preset);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn save_user_preset(preset: &Preset) -> Result<PathBuf, String> {
    let dir = user_preset_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe: String = preset.name.chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let path = dir.join(format!("{}.json", safe.trim()));
    let json = serde_json::json!({
        "name": preset.name,
        "values": preset.values,
        "bools": preset.bools,
    });
    std::fs::write(&path, serde_json::to_string_pretty(&json).unwrap())
        .map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn delete_user_preset(name: &str) -> Result<(), String> {
    let safe: String = name.chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let path = user_preset_dir().join(format!("{}.json", safe.trim()));
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

fn parse_preset(text: &str) -> Option<Preset> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let name = v.get("name")?.as_str()?.to_string();
    let mut values = BTreeMap::new();
    if let Some(obj) = v.get("values").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let Some(f) = val.as_f64() { values.insert(k.clone(), f as f32); }
        }
    }
    let mut bools = BTreeMap::new();
    if let Some(obj) = v.get("bools").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            if let Some(b) = val.as_bool() { bools.insert(k.clone(), b); }
        }
    }
    Some(Preset { name, genre: "User".into(), factory: false, values, bools })
}
