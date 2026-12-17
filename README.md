<img src="assets/icon.png" width="96" alt="Mastering Reality icon">

# Mastering Reality

All-in-one mastering plugin for Windows (VST3 + standalone), named for
the band Reality Shift. Built to replace a whole mastering chain with
one window — load a reference track, let it learn and auto-dial the
settings, then fine-tune by ear. Two looks: a clean professional
Normal mode, and Reality Shift
Mode, a full space theme with section names from Reality Shift songs.
Free and open source (GPL-3.0).

**[Download the latest release](https://github.com/shawnrodis/MasteringReality/releases/latest)**

## Demo

https://github.com/user-attachments/assets/e37ef656-0836-432e-bf99-3c37f514e0dd

*One minute of Mastering Reality at work
in a DAW session: Full Auto
has learned from the reference track and locked, and the loudness
meters settle in around the -14 LUFS streaming target with true peak
held at the ceiling.*

## Screenshots

### Normal mode

Clean professional look: dark charcoal modules with a restrained teal accent.

![Mastering Reality — Normal mode, main window](docs/screenshots/normal-main.jpg)

*The main window in Normal mode: the whole mastering chain in one
place — limiter and loudness meters across the top, reference-match EQ
on the left, multiband and glue compressors in the middle, front end,
room corrector, and app controls on the right. Everything is visible at
once, no scrolling.*

![Mastering Reality — Normal mode, Advisor](docs/screenshots/normal-advisor.jpg)

*The optional Advisor in Normal mode: ask a question in plain words and
a local AI model (Ollama, running on your own computer) reads the
plugin's measurements and suggests tweaks. Nothing changes until you
press Apply.*

![Mastering Reality — Normal mode, Manual](docs/screenshots/normal-manual.jpg)

*The built-in manual in Normal mode: a plain-language guide inside the
plugin covering the workflow, every section, presets, and the Advisor —
no separate document needed.*

### Reality Shift Mode

Full space theme with Reality Shift song-title section names.

![Mastering Reality — Reality Shift Mode, main window](docs/screenshots/reality-shift-main.jpg)

*The main window in Reality Shift Mode: the same mastering chain with a
full space theme — starfield, violet nebula, and section names taken
from Reality Shift songs, like Fractured Match EQ, Atomic Multiband
Compressor, and Elephant Glue + Soft Clip.*

![Mastering Reality — Reality Shift Mode, Advisor](docs/screenshots/reality-shift-advisor.jpg)

*The Advisor in Reality Shift Mode: same local-AI helper, space-themed.
It proposes changes in plain language and only moves the knobs when you
approve them.*

![Mastering Reality — Reality Shift Mode, Manual](docs/screenshots/reality-shift-manual.jpg)

*The built-in manual in Reality Shift Mode: the same guide, with the
space-themed names (Interstellar Auto instead of Full Auto, and so on).*

### In action

![Mastering Reality — Full Auto learning in the DAW, Normal mode](docs/screenshots/in-action-normal-full-auto.png)

*In action in the DAW (Normal mode): Full Auto is learning from a
loaded reference track — the EQ curve, multiband thresholds and ratios,
and glue settings are adjusting live as the song plays, with progress
bars showing how far the learning has got. Input level reads JUST
RIGHT.*

![Mastering Reality — Interstellar Auto locked, loudness learning, Reality Shift Mode](docs/screenshots/in-action-reality-shift-interstellar.png)

*In action (Reality Shift Mode): Interstellar Auto has finished
learning and locked its settings (green DONE / LOCKED bar), and Auto
Loudness has taken over, learning the output gain needed to hit the
-14 LUFS target for streaming. The master is sitting at -14.9 LUFS
integrated with true peak held at -1.0 dBTP.*

![Mastering Reality — Advisor proposing an EQ tweak, Normal mode](docs/screenshots/in-action-normal-advisor-apply.png)

*In action (Normal mode): the Advisor answers "Mix is a tad bright"
by proposing a concrete EQ tweak — band 8 (12 kHz) gain from +1.2 dB
to +0.8 dB — shown in plain knob names under "Proposed changes
(nothing applied yet)". **Apply advisor suggestions** and **Discard**
stay pinned at the bottom, always reachable; nothing moves until
Apply is pressed.*

## What's inside

- **Full Auto / Interstellar Auto** — one switch learns from a loaded
  reference track during playthrough: it matches the EQ curve and dials
  the multiband and glue compressors, watching the settings adjust
  live, then locks them and switches itself off. Auto Loudness then
  learns on its own (sequenced after, so it isn't chasing a moving
  target) and locks the output gain for your loudness target. Without
  a reference it still works, nudging toward a balanced curve.
  Individual **Auto match EQ only** / **Auto suggest** buttons learn
  just their section the same way, and learning overrides manual EQ
  settings (Undo in the header steps back).
- **Reference curve matching** — load a reference track (MP3/WAV/FLAC)
  and see its tonal curve against yours (harsh top end, thin low end,
  scooped mids), with the reference's own LUFS/true-peak readout and a
  level-matched **A/B REFERENCE** button. Loading a reference alone
  changes nothing until you engage an auto control.
- **True parametric EQ** — eight numbered, draggable nodes
  (frequency/gain, scroll for Q, bell/shelf types), every selected-node
  field editable, the primary curve is the actual combined filter
  response, live spectrum analyzer (L+R sum, L/R, stereo width), and
  per-band **dynamic EQ** (threshold + range; range 0 = off).
- **Auto loudness for streaming** — BS.1770 LUFS metering (integrated,
  short-term, momentary, true peak, LUFS history graph) with a
  learn-then-lock output gain, -14 LUFS integrated and a -1.0 dBTP
  true-peak ceiling by default. The Target knob snaps to platform
  targets: -19 Spotify Quiet, -16 Apple Music, -15 Deezer,
  -14 Spotify/YouTube/Amazon/Tidal, -11 Spotify Loud, -9 CD/club.
- **Multiband compressor** (four bands) and **glue bus compressor** —
  auto-suggested from your track (and the reference, when loaded),
  gentle by design with per-band makeup so perceived volume is
  preserved, every value fine-tunable.
- **Soft clipper** (Drive; Pineapple Drive in Reality Shift Mode) for
  perceived loudness — never hard clipping — into a **true-peak
  limiter** whose ceiling is always enforced after output gain.
- **Front End** — 30 Hz low cut (high-pass) plus an adjustable
  resonant low-pass filter (Gain / Cut Off / Resonance, default wide
  open), with a live response display.
- **Room resonance corrector** — power button plus Frequency / Gain / Q
  knobs (default 120 Hz / -15 dB / Q 10). Monitor-only: it
  auto-bypasses during offline render, so the correction never prints
  into your bounce.
- **Guardrails** — auto corrections are capped gentle, ranges are sane,
  and warnings flag deep gain reduction, excess drive, or an extreme
  target, so you have to try hard to make a master sound bad. A live
  **INPUT LEVEL** traffic light (red TOO HOT, amber TOO QUIET, green
  JUST RIGHT, grey NO SIGNAL) with one-click trim, plus a mono check
  and phase correlation meter.
- **Genre presets** — header browser (prev/next, genre-grouped
  dropdown, save/delete, Restore preset). Factory library: Default/Flat,
  Spotify Ready, Rock, Pop, Hip-Hop, EDM, Country, Jazz, Classical,
  Acoustic/Folk, R&B/Soul, Punk, Indie, Cinematic, Podcast, and metal
  subgenres (Progressive, Slam, Deathcore, Death Metal, Technical
  Death Metal, Thrash, Black Metal, Doom/Sludge, Metalcore, Djent,
  Groove, Power, Symphonic, Nu Metal, Hardcore). Every factory preset
  targets -14 LUFS / -1.0 dBTP; genre character lives in the
  EQ/compression/drive. User presets are JSON files in
  `Documents/Mastering Reality/Presets` and capture every parameter,
  room corrector included. Preset = starting point, reference =
  target.
- **Advisor (optional)** — a local AI helper via
  [Ollama](https://ollama.com) running on your own computer
  (127.0.0.1:11434). Ask a question in plain words; it reads the
  measurements and proposes changes in plain knob names. Nothing
  changes until you press **Apply advisor suggestions** (guardrail-
  clamped, Undo snapshot first, Discard available). Off by default,
  zero polling — it only contacts Ollama when you ask.
- **Master report, codec preview, album mode** — export a settings/
  loudness report to Downloads, audition a rough streaming-encode
  approximation (monitor-only, never prints), and save per-track
  loudness snapshots to check consistency across an album.
- **Standalone app** — same mastering chain plus Screenshot (captures
  the main window, Advisor, and Manual to Downloads) and auto-update:
  it checks for updates on every opening, including same-version
  patches (a replaced installer asset is detected by its
  name/size/date/digest fingerprint, not just the version number).
  **Update now** downloads the installer, verifies its size and
  SHA-256 digest, closes the app, installs silently (one Windows
  permission prompt), and reopens it; **Dismiss** hides the offer
  until the next opening; **Manual** opens the release page to
  download it yourself. Check for updates and Reinstall / patch do
  the same on demand and never downgrade. Updating is
  standalone-only — the VST3 never updates itself, so close your
  DAW before updating if the plugin is loaded. Every parameter is
  exposed for DAW automation in the VST3.

## Install

Download `MasteringReality-Setup-*.exe` from the
[latest release](https://github.com/shawnrodis/MasteringReality/releases/latest)
and run it (Windows). The VST3 installs to the standard
`C:\Program Files\Common Files\VST3` folder by default, with a
custom path page in the installer; the standalone app installs
alongside it. Unsigned personal project — Windows SmartScreen may warn
on first run ("More info" -> "Run anyway").

**Mac?** Not officially, sorry. Mac DAWs split two ways — Cubase,
Ableton, Reaper, Studio One, and FL Studio load VST3, while Logic and
GarageBand only load AU — so supporting Mac properly means building,
testing, and maintaining both formats. On top of that, macOS blocks
unsigned/un-notarized plugins unless the developer pays for an Apple
Developer account ($99/year) to sign and notarize them, and unsigned
builds need Terminal workarounds that break between macOS versions.
That's a lot of cost and upkeep for a free hobby plugin, so Windows
is the supported platform. The code is Rust + nih-plug, which
supports Mac VST3/AU, so if you're on a Mac and want to port it,
you're more than welcome to — fork it, build it, and PRs are
appreciated.

## Manual

The same manual is built into the plugin (**Manual** button in the
header).

1. Load a reference track (**Load reference…**), or skip it — the auto
   controls still work without one.
2. Play your song through once — the plugin analyzes its tonal curve
   and loudness live. Watch the **INPUT LEVEL** light: if it reads TOO
   HOT, use the one-click trim.
3. Flip **Full Auto** (Interstellar Auto in Reality Shift Mode) ON in
   Reference Match: it learns during playthrough — matching the EQ to
   the reference and dialing the multiband and glue compressors, with
   the curve and knobs adjusting live and progress bars filling — then
   locks the settings and switches itself off. Auto Loudness then
   starts learning automatically and locks the output gain for your
   LUFS target (-14 default, ceiling -1.0 dBTP). Re-engage any of them
   to re-learn. Set **Amount** and drag the EQ nodes any time;
   touching a multiband/glue knob hands you manual control (settings
   stay where they are).
4. The GR strip in the loudness bridge shows every compressor
   (multiband bands, Glue, Limiter) with peak-hold — a little movement
   is glue, constant deep GR is squashing.
5. Add **Soft Clip Drive** (Pineapple Drive in Reality Shift Mode) for
   perceived loudness if needed.
6. **A/B REFERENCE** checks your master against the reference,
   level-matched. **Undo** (header) steps back through auto/preset/
   advisor changes. Preset loads keep the locked loudness gain and
   never switch the auto controls off; **Restore preset** resets
   everything to the selected preset's saved values. Individual
   **Auto match EQ only** / **Auto suggest** buttons learn just their
   section; **Remove reference** clears the reference (settings stay).
7. Rendering/bounce: locked settings and locked loudness gain apply
   fixed, anything still learning freezes at its current values, and
   the room corrector auto-bypasses so it never prints.

- **Front End**: low cut (30 Hz default) + resonant low-pass
  (Gain / Cut Off / Resonance, wide open by default), with a live
  response display.
- **Room Corrector**: power button plus Frequency / Gain / Q knobs
  (default 120 Hz / -15 dB / Q 10), monitor-only, auto-bypassed
  during offline render — never prints.
- **Presets**: every factory preset targets -14 LUFS with a
  -1.0 dBTP ceiling; genre character lives in EQ/compression/drive.
  Target knob remains adjustable after loading, and snaps to platform
  loudness targets (see Genre preset notes).
- **Advisor (optional)**: press **Advisor** in the header, type a
  question (or leave it blank for a general read), press **Ask
  advisor**. Needs [Ollama](https://ollama.com) running locally at
  127.0.0.1:11434; the Model picker lists your installed models and
  remembers your choice. It reads the measurements (curve difference,
  gain reduction, LUFS/true peak, settings, preset) — it cannot hear
  your audio — and proposes changes in plain knob names; nothing
  changes until you press **Apply advisor suggestions** (Undo snapshot
  taken first), or **Discard**. If Ollama isn't reachable it just says
  so; everything else works without it. Typing: click the question box
  first; spaces are rescued even when the DAW grabs the spacebar for
  transport, and if other keystrokes still go missing, enable the
  DAW's send-all-keyboard-input-to-plugin option for this plugin
  (REAPER: right-click the plugin in the FX chain; FL Studio: wrapper
  keyboard-focus option).
- **Standalone**: Screenshot captures the main window, Advisor, and
  Manual to your Downloads folder. It checks for updates on every
  opening (new versions and same-version patches alike): Update now
  installs the verified installer silently and reopens the app,
  Dismiss hides the offer until the next opening, and Manual opens
  the release page for a by-hand download. Check for updates and
  Reinstall / patch keep it current on demand (never downgrades).
  The VST3 never updates itself.
- **Knobs**: drag vertically, Shift for fine, double-click resets.

## Setting up the local AI Advisor (optional)

The Advisor is powered by [Ollama](https://ollama.com), a free program
that runs AI models on your own computer. Nothing is sent to the
cloud, and everything else in Mastering Reality works without it.

1. **Install Ollama** from [ollama.com](https://ollama.com) (Windows
   installer). It runs quietly in the background after install.
2. **Download a model.** Open a terminal (PowerShell or Command
   Prompt) and run:

   ```
   ollama pull qwen2.5:3b
   ```

   That's the recommended starter model (about 2 GB). Bigger models
   (for example `qwen2.5:7b` or `llama3.1:8b`) give better answers
   if your computer has the RAM/VRAM for them; any chat model works.
3. **Open the Advisor** in Mastering Reality (header button). The
   Model picker lists your installed models automatically — pick one.
4. **Ask away.** Type a question like "Mix is a tad bright" or leave
   it blank for a general read, then press **Ask advisor**. Proposed
   changes appear in plain knob names; nothing changes until you
   press **Apply advisor suggestions**.

Troubleshooting:

- *"Advisor not reachable"* — Ollama isn't running. Start it from the
  Start menu (or run `ollama serve` in a terminal), then ask again.
- *Model not listed* — pull it first with `ollama pull <model>`, then
  reopen the Advisor panel.
- *Slow answers* — the model runs on your hardware; smaller models
  answer faster. The plugin never polls Ollama in the background — it
  only contacts it when you press **Ask advisor**.

**Reality Shift Mode** (top-right toggle, off by default, remembered):
clever Reality Shift song-title section names — Fractured Match EQ,
Atomic Multiband Compressor, Elephant Glue + Soft Clip, Pineapple
Drive, Zero Oxygen Front End, Moonlight Room Corrector, Shattering
Limiter, Interstellar Auto — in a full space theme (starfield, violet
nebula, amber corona glow). Normal mode is the default view; leave
Reality Shift Mode off for plain functional titles
(Full Auto, Drive, and so on) and a clean professional look: dark charcoal modules, restrained
teal/cyan accent, subtle header dividers.

## Genre preset notes

Preset values follow well-published mastering guidance (iZotope's
mastering guides, Mastering The Mix, Bobby Owsinski): classical,
jazz, and cinematic get minimal compression and extra true-peak
headroom; EDM/hip-hop get firm low-band control (keep the sub
mono-compatible in your mix); metal subgenres keep lows tight with
high-mid presence; podcast pushes speech presence with controlled
dynamics — podcast convention is -16 LUFS mono, kept at -14 here
per the all-presets streaming rule (set Target to -16 manually for
podcast platforms that ask for it).

**Loudness targets** (verified 2026): Target LUFS knob snaps to
-19 Spotify Quiet, -16 Apple Music, -15 Deezer, -14 Spotify /
YouTube / Amazon / Tidal (default), -11 Spotify Loud, -9 CD/club.

## Version

Current release: **v0.2.3** — standalone auto-update: on-opening
check for new versions and same-version patches (installer-asset
fingerprint), Update now with verified download and silent
elevated install + reopen, Dismiss, and a Manual download
fallback; the VST3 never self-updates. Earlier releases were
patched in place as fixes and features landed — every patch is
documented in the
[release notes](https://github.com/shawnrodis/MasteringReality/releases),
and the installer asset is replaced with the patched build (version
number unchanged), which the fingerprint check now detects.
Reinstall / patch in the standalone always installs the latest
build. **To check for updates, open the standalone app** — the
VST3 never checks (nothing self-swaps inside your DAW), and
updating via the standalone also updates the VST3, since one
installer carries both.

**Patched 2026-12-17 (same version):** standalone no longer leaves
a console window open (panics log to
`%LOCALAPPDATA%\MasteringReality\standalone.log`), and the default
audio period is 2048 samples so WASAPI's device period no longer
panics the audio backend. Icon-cache bust — the
installed shortcut icon now uses a new filename
(`MasteringReality-icon-v2.ico`), old icon file removed, shortcuts
recreated, and the shell notified, so Windows stops showing the
old blue planet+orbit icon in the taskbar/desktop. CI now verifies
the current icon image bytes inside the standalone exe.

**Patched again 2026-12-17 (same version):** the standalone
window's title-bar icon now shows the fractured-planet icon instead
of Windows' generic icon (the window is created with no class icon,
so the standalone sets it from the embedded resource on startup).

## Donations

Mastering Reality is free and open source, and it will stay that way.
If it helped your music and you'd like to say thanks, donations are
completely optional — any amount is good, and no amount is expected.

- **Venmo:** [@Shawn-Rodis](https://venmo.com/u/Shawn-Rodis)
- **Cash App:** [$ShawnRodis](https://cash.app/$ShawnRodis)

You can also support the band **Reality Shift** — the plugin's
namesake — by following them on
[Facebook](https://www.facebook.com/realityshiftrva) and
[Instagram](https://www.instagram.com/realityshift.rva), and checking
them out on all major streaming platforms
([Spotify](https://open.spotify.com/artist/31NOkHyPoOhlVaEwMGkXLR),
[Bandcamp](https://realityshiftrva.bandcamp.com), Apple Music, and
more).

## License

GPL-3.0 — see [LICENSE](LICENSE).
