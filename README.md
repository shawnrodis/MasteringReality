<img src="assets/icon-readme.png" width="96" alt="Mastering Reality icon">

# Mastering Reality

A free mastering plugin for Windows, as a VST3 for your DAW and as a
standalone app. There is a Mac build too now — beta, see below. It's named for my band, Reality Shift.

I built this because I wanted a free mastering tool that could do the
whole job in one window, and I put a lot of my own audio production
knowledge into how it behaves.

**[Download the latest release](https://github.com/shawnrodis/MasteringReality/releases/latest)**

Load a reference track, let Full Auto learn from it while your song
plays, then fine-tune by ear. There are two looks: a clean Normal
mode, and Reality Shift Mode, a space theme that renames the sections
after Reality Shift songs. The chain is the same either way.

## Demo

https://github.com/user-attachments/assets/e37ef656-0836-432e-bf99-3c37f514e0dd

*Full Auto has learned from the reference and locked. Loudness sits
around the -14 LUFS streaming target, true peak held at the ceiling.*

![Mastering Reality, Normal mode](docs/screenshots/normal-main.jpg)

*Normal mode: the whole chain in one window, no scrolling.*

![Mastering Reality, Reality Shift Mode](docs/screenshots/reality-shift-main.jpg)

*Reality Shift Mode: same chain, space theme, song-title section names.*

## The chain

Roughly in signal order:

- **Front End.** 30 Hz low cut plus an adjustable resonant low-pass.
- **Reference Match EQ.** Eight draggable parametric bands with
  per-band dynamic EQ and a live spectrum analyzer. Load a reference
  track (MP3/WAV/FLAC) to see its curve against yours, with a
  level-matched A/B button. Loading a reference changes nothing until
  you engage an auto control.
- **Multiband compressor** (four bands) and a **glue bus compressor**.
  Full Auto dials these in from your track and the reference, gently,
  and you can override any knob by hand.
- **Soft clipper** into a **true-peak limiter**. The ceiling is always
  enforced after output gain.
- **Auto Loudness.** BS.1770 LUFS metering with a learn-then-lock
  output gain. Defaults are -14 LUFS integrated and -1.0 dBTP. The
  Target knob snaps to common platform values, from -19 (Spotify
  Quiet) to -9 (CD/club).
- **Room Corrector.** Monitor-only resonance fix. It auto-bypasses
  during offline render, so it never prints into your bounce.
- **Presets.** Genre starting points (rock, pop, hip-hop, EDM, jazz,
  classical, podcast, a long list of metal subgenres, and more), all
  targeting -14 LUFS / -1.0 dBTP. Your own presets save as JSON in
  `Mastering Reality/Presets (Documents on Windows, ~/Library/Application Support on Mac)`.

There are also guardrails throughout: capped auto corrections,
warnings for deep gain reduction or excess drive, an INPUT LEVEL
traffic light with one-click trim, mono check, and a phase meter. A
plain-language manual is built in under the **Manual** button, and
every parameter is exposed for DAW automation in the VST3.

Typical run: load a reference (optional), play the song through with
Full Auto on, let it lock, then let Auto Loudness learn its gain.
Adjust Amount or drag EQ nodes any time. Undo steps back through
auto, preset, and Advisor changes.

## AI Advisor (optional)

The Advisor is a local AI helper powered by
[Ollama](https://ollama.com) running on your own computer. Ask a
question in plain words, like "mix is a tad bright," and it reads the
plugin's measurements and proposes changes in plain knob names.
Nothing moves until you press **Apply advisor suggestions**, and you
can discard instead. It can't hear your audio; it works from the
measurements. It's off by default, contacts Ollama only when you ask,
and everything else works without it.

To set it up: install Ollama, run `ollama pull qwen2.5:3b` in a
terminal (about 2 GB; bigger models give better answers if your
machine can handle them), then open the Advisor and pick your model.
If it says "Advisor not reachable," Ollama isn't running.

![The Advisor proposing an EQ tweak](docs/screenshots/in-action-normal-advisor-apply.png)

## Install

Download `MasteringReality-Setup-*.exe` from the
[latest release](https://github.com/shawnrodis/MasteringReality/releases/latest)
and run it. The VST3 goes to the standard
`C:\Program Files\Common Files\VST3` folder (the installer lets you
pick another path) and the standalone installs alongside it. It's an
unsigned personal project, so Windows SmartScreen may warn on first
run. Choose "More info," then "Run anyway."

On a Mac, use the beta build under Updates below (v0.2.5). No AU
version, so Logic can't load it, and it's unsigned — I haven't paid
for Apple signing and notarization for a free hobby plugin.

## Updates

**To update, open the standalone app.** Updates are automatic by
default, no button press: it checks on every opening and about
every 6 hours while it stays open, including same-version patches, then
downloads, verifies, installs, and reopens itself with your knob
settings restored. If audio is playing when an update is found, it
is staged instead and installs at the next idle moment — audio
quiet for a minute, nothing fullscreen — or on the next
opening; it never cuts a
session off mid-playback. There is no rollout delay: outside
those quiet moments, an update installs as soon as it is found.
During a fullscreen game the download and verification still
happen silently in the background — no focus steal, no prompt —
and only the restart waits for a safe moment.
A verified rollback copy of the current build is kept before installing
(same-version patches included):
if a new build crashes on its first launch, the next launch
rolls back automatically and logs it, and a failed download or
verification simply leaves the current version running. The App
section always shows a status line with the version, last check
time, and result, and after an update a dismissible note offers
the changelog. If Launching Reality is keeping a fresh update
catalog that already covers this app, the background check defers
to it and skips its own GitHub request; **Check for updates** and
**Reinstall / patch** always check GitHub directly. The manual
buttons are still there: **Check for
updates**, **Update now** (installs a staged update immediately),
**Dismiss**, **Manual**, and **Reinstall / patch**. The VST3 never
checks and never updates itself, but updating through the
standalone also updates the VST3, since one installer carries
both. If your DAW has the plugin loaded during an update, the standalone updates first and the VST3 file is never swapped under the DAW: it is staged, logged, and swapped in automatically once the DAW closes, no button press.

Current release is **v0.2.5**: the Mac build. Same app,
same features — analyzer, loudness, A/B, presets, the
Ollama advisor, automatic updates through the standalone —
as a universal (Apple Silicon + Intel) standalone app and
VST3. I own a Mac but I mix on Windows, so the Mac build
is beta and less field-tested than the Windows one. Logic
is not supported: Logic only loads AU plug-ins, and this
is VST3. It should work in VST3 hosts like Ableton Live,
REAPER, Cubase, FL Studio, Studio One, and Bitwig.

Mac install: download `MasteringReality-macOS-v0.2.5.dmg`,
open it, drag **Mastering Reality.app** onto the
Applications shortcut in the DMG window, and copy
**MasteringReality.vst3** into
`~/Library/Audio/Plug-Ins/VST3/` by hand (Finder: Go > Go
to Folder, paste that path — plug-ins have no standard
drag target, and the VST3 does not go in Applications).
The build is unsigned,
so macOS blocks it the first time — right-click the app
and choose Open, or run
`xattr -dr com.apple.quarantine "/Applications/Mastering Reality.app"`
and the same for the VST3 in Terminal. Open the standalone
once, allow microphone access if asked, then rescan
plug-ins in your DAW. After that, updates work like
Windows: open the standalone and it updates itself and
the VST3, downloading and mounting the DMG itself. The DMG
also has a README-Mac.txt with these steps.

Patched 2026-12-28 (Defender hardening, same v0.2.5,
Windows installer and Mac DMG replaced in place): the
standalone, VST3, update helper, and installer now carry
proper version info (company, product, file version)
instead of none. Updates, rollbacks, and the pending-VST3
waiter no longer run through hidden scripts — they use a
small named helper program (MasteringRealityUpdateHelper)
installed beside the app and copied to the LocalAppData
update cache under its real name, where downloaded
installers also live now instead of the temp folder.
Registry reads, browser opens, and the OS-version probe go
through Windows APIs directly, with no reg/cmd/script-host
children at all. Nothing about updating changed: the
standalone still updates itself and the VST3 (never from
inside a DAW), the VST3 swap still waits for your DAW to
close, and rollback still restores the previous build.
The log gained a startup state line (installed/pending/
staged update fingerprint, autostart — there is none —
and whether the exe, helper, and shortcuts are present,
so a quarantined file shows up in the log), update-cache
names, elevation/UAC outcomes, and Defender-relevant
error classification (quarantined, blocked, declined).
Export log to Downloads (Manual panel) saves a timestamped,
sanitized diagnostics copy in your Downloads folder to
upload, and one is written there automatically when an
update fails or a file looks quarantined — crash reports
already land there too.

Patched 2026-12-28: the Windows installer now registers a
proper uninstall entry with DisplayVersion and writes a
plain version.txt into the install folder (the Mac app
bundle carries one too), so other tools can tell which
version is installed without running the app — the silent
auto-update refreshes both on every patch. The standalone
update check is conditional now (ETag/304, so an unchanged
release costs no GitHub rate limit) and logs the release
catalog's age and when it last answered successfully; a
failed or rate-limited check no longer erases that, an
unknown rate-limit reset is logged as unknown, only the
exact installer asset for the release version is accepted,
and a draft/prerelease answer is refused. The update
helper logs rotate at 1 MiB like the main diagnostics log,
identical repeated log lines throttle to a count, the
startup line names pid and elevation, and a long standalone
session logs an hourly heartbeat. Update now, Dismiss,
Manual, Check for updates, and Reinstall / patch now lock
(disabled, with a spinner and progress) from the first press
or the start of an automatic check/download until a terminal
state — up to date, held, failed, or closing to install — so
a double-click cannot retrigger them; a staged/deferred
update keeps Check/Reinstall locked while Update now stays
available to force it, and the unlock reason is shown in the
status line and logged. Screen enters (main/Advisor/Manual),
button hits, and action outcomes are logged throttled and
sanitized (labels only, truncated), and both overlays open
at once warns as a navigation mismatch. Same v0.2.5,
Windows installer and Mac DMG replaced in place.

Patched 2026-12-24: the Mac download is a proper DMG now
instead of a zip — same app and VST3 inside, with an
Applications shortcut to drag onto and the VST3 path
spelled out in README-Mac.txt. Automatic updates on Mac
download, verify, and mount that same DMG; there is no
separate zip. If you installed the earlier zip build of
v0.2.5, install this DMG once by hand — that build only
knows how to look for a zip — and updates are automatic
from then on. Windows installer unchanged. Same v0.2.5,
Mac asset replaced in place.

v0.2.4 made that standalone update
fully automatic (opening + periodic, staged while audio plays).
Patched 2026-12-24: A/B reference playback no longer blocks
the audio thread on the UI lock — a contended block keeps
playing the last reference state instead of waiting — and
same-version patches now keep a rollback copy too: the
installed standalone and VST3 are backed up before the patch
installs, so a patch that crashes on first launch rolls back
to the previous build automatically (the VST3 restore still
waits for your DAW to close if it has the plugin loaded).
Same v0.2.4, rebuilt in place.
Patched 2026-12-24: update timing simplified — an update
installs and restarts as soon as it is found, deferring only
while audio plays or another app is fullscreen.
Patched 2026-12-24: lighter on the audio thread, same sound —
the spectrum analyzer only runs FFTs for the mode you selected
(Off/sum 1 FFT instead of 6, S/M 2, L/R 3; unselected traces
hold until reselected), loudness gating and true-peak run in
the linear domain with no per-block allocations, and constant
per-sample math (trim, makeup gains, compressor/limiter/clip
coefficients) is computed once per block. The VST3 still never
updates itself; the standalone update path is unchanged.
Patched 2026-12-24: removed the one-hour staged-rollout wait
(server machines no longer go first) — updates install as soon
as they are found. The VST3 swap-when-DAW-closed behaviour
is unchanged.
Patched again 2026-12-24 after an auto-install audit: a build
that crashes on first launch and rolls back is not
auto-installed again (a patched build still is; Reinstall /
patch forces it), declining the Windows permission prompt
pauses automatic install of that build for a day (Update now
bypasses), and the pending-VST3 backstop no longer mistakes
the Common Files folder permissions for a DAW lock or spawns a
duplicate permission prompt while the installer's own waiter
is finishing the swap.
It also idles lighter: the editor redraws at 4 frames/s instead
of 30 when silent, and the audio thread no longer allocates a
fresh multiband filter bank every 512 samples or blocks on UI
locks.
v0.2.3 added the standalone auto-update; its last patch
(2026-12-21) was the backgroundless Windows icon.

Older releases and patch notes are on the
[Releases page](https://github.com/shawnrodis/MasteringReality/releases).

If something misbehaves, open the **Manual** panel and press
**Send log**: it opens a prefilled GitHub issue in your browser
with the recent log (paths/usernames redacted, truncated to
fit) for you to review, edit, and submit — nothing is sent
until you submit it. **Copy log** in the same panel copies the
whole log instead: a diagnostics log (on by default, toggle in the same
panel, in the standalone and the VST3) records startup/build,
host sample rate/block size, preset/reference loads, auto
learn/lock timings, Advisor and update events, ceiling/clip
summaries, and errors — no audio. It lives in
`Mastering Reality/mastering-reality.log (Documents on Windows, ~/Library/Application Support on Mac)` and rotates
at about 1 MB. If it crashes, a timestamped
`MasteringReality-crash-….log` report (version/build, host,
panic, backtrace, recent log) is written to your Downloads
folder — send that file when reporting the crash.

## Requirements

- Windows, or a Mac for the beta build. A VST3 host for the plugin (the standalone needs no DAW)
- Optional, for the Advisor: [Ollama](https://ollama.com) and a local
  chat model

## Donations

Free and open source, and staying that way. If it helped your music
and you want to say thanks, donations are optional:
[Venmo @Shawn-Rodis](https://venmo.com/u/Shawn-Rodis) or
[Cash App $ShawnRodis](https://cash.app/$ShawnRodis). Following
Reality Shift helps too:
[Facebook](https://www.facebook.com/realityshiftrva),
[Instagram](https://www.instagram.com/realityshift.rva),
[Spotify](https://open.spotify.com/artist/31NOkHyPoOhlVaEwMGkXLR),
[Bandcamp](https://realityshiftrva.bandcamp.com).

## License

GPL-3.0. See [LICENSE](LICENSE).
