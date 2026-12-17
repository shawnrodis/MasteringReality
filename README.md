<img src="assets/icon.png" width="96" alt="Mastering Reality icon">

# Mastering Reality

All-in-one mastering plugin (VST3 + standalone), charcoal hardware-console look with ion-blue accent and a space touch, named for the band Reality Shift. Built to replace a whole mastering chain
with one window — and to auto-dial the settings, leaving the fine-tuning
to you.

## Screenshots

### Normal mode

Clean professional look based on iZotope Ozone 12 Advanced.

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

## What's inside

- **Reference curve matching** — load a reference track (MP3/WAV/FLAC),
  play your song through once, and it shows the tonal difference
  (harsh top end, thin low end, scooped mids) and auto-dials a corrective
  EQ. Amount knob + per-band fine-tuning after.
- **Auto loudness for Spotify / DistroKid** — BS.1770 LUFS metering
  (integrated, short-term, momentary, true peak) with one-click gain to
  -14 LUFS integrated and a -1.0 dBTP true-peak ceiling.
- **Multiband compressor** — auto-suggested settings from your track's
  band dynamics, every value fine-tunable.
- **Glue bus compressor**, **soft clipper** (perceived loudness, never
  hard clipping), **true-peak limiter**.
- **30 Hz low cut** (high-pass) and an adjustable **low-pass filter**
  (GLow replacement, default open like the "All Pass" preset).
- **Room resonance corrector** — monitor-only notch filters (default
  120 Hz / -15 dB / Q 10) that auto-bypass during offline render so the
  correction never prints.
- **A/B against the reference**, level-matched.
- **Live INPUT LEVEL traffic light** in the bridge — red TOO HOT,
  amber TOO QUIET, green JUST RIGHT (grey NO SIGNAL), with hysteresis
  so it never flickers, plus a live input peak readout.

## Install

Run the installer from the latest release. The VST3 installs to the
standard `Common Files\VST3` folder (path selectable in the installer);
the standalone app installs alongside it.

## License

GPL-3.0. Unsigned personal project — Windows SmartScreen may warn on
first run ("More info" -> "Run anyway").

## v0.2.2 (patched)

Patch (2026-12-16, ninth in-place patch): footer status bar removed
(it duplicated the bridge INPUT LEVEL indicator); reclaimed height
goes to the bridge and main sections. Bridge fixes: big LUFS
readout fits with its minus sign, GR strip fully inside the bridge
(width budget now measured from the actual cells), LUFS history
taller with axis labels. Reference Match header tidied: big AUTO renamed
**Interstellar Auto**, description beside the switch, reference name/hint beside the
Auto match button, no orphan lines. Input classifier: peaks above
-1 dB always read TOO HOT (unit-tested, incl. +1.8 dB). Status
text now shows in the App section. Installer asset replaced;
version unchanged.

Patch (2026-12-16, seventh in-place patch): learning progress bars
by the Interstellar Auto switch, Auto Loudness switch, section Auto suggest
buttons — fill as analysis settles, green
DONE / LOCKED at 100%. Redundant EQ fader row removed (parametric
nodes carry the gains); the EQ graph is much larger, with band-gain
readouts beside the Amount knob. Live INPUT LEVEL
traffic-light indicator in the meter bridge — red TOO HOT (peaks
above -1 dB or RMS above -12 dB), amber TOO QUIET, green JUST RIGHT,
grey NO SIGNAL; hysteresis on every transition, live peak readout.
Installer asset replaced; version unchanged.

Patch: 2K/4K support — the auto-scale zoom cap is raised (1.6 -> 2.6)
so the editor fills 2560x1440 and 3840x2160 windows instead of sitting
small; layout tests now cover ten window sizes including 2K and 4K.
The v0.2.2 release installer asset was replaced with this patched build;
version number unchanged.

Layout patch: the editor now derives every section from the actual
window size and auto-scales (zoom) to fit smaller windows/DAW scaling
instead of overflowing — everything visible, no scrolling, at any
window size. Layout math is unit-tested headlessly at several window
sizes in CI. Silence now shows empty meters and "--" readouts instead
of full pink bars at 0.0.

## v0.2.1

Layout fix: fixed pixel-budget editor (1380x900), everything visible at once, no scrolling, no overlap. v0.2.0 overflowed in the DAW. Compressor Auto suggest is now reference-aware: with a reference loaded, multiband/glue suggestions move your band dynamics toward the reference's (gentle, capped, fine-tunable); without one, behavior is unchanged.

## v0.2.0

Editor redesign: custom rotary knobs (drag vertically, Shift for fine,
double-click resets), parametric EQ graph, meter bridge with big LUFS
readout, two-column layout. Room resonance corrector is now a plain
on/off button (fixed 120 Hz / -15 dB / Q 10, monitor-only).

## Manual

1. Load a reference track (**Load reference…**).
2. Play your song through once — the plugin analyzes its tonal curve
   and loudness live.
3. Flip the **Interstellar Auto** switch in Reference Match ON: it matches the EQ
   to the reference and dials multiband + glue, refining smoothly
   while it stays on. Set **Amount** and drag the EQ nodes
   any time; touching a multiband/glue knob switches Interstellar Auto off for
   manual control (settings stay). The graph is a parametric-EQ
   view: steel = reference, light blue = your track, bright blue
   with band nodes = after EQ, filled area = the correction.
4. The GR strip in the loudness bridge shows every compressor
   (multiband bands, Glue, Limiter) with peak-hold — a little movement
   is glue, constant deep GR is squashing.
5. Add **Soft Clip Drive** for perceived loudness if needed.
6. Flip **Auto loudness** ON: it learns during playthrough,
   then locks a fixed output gain for your LUFS target (-14
   default, Spotify / DistroKid, ceiling -1.0 dBTP) and
   switches itself off. Render uses the locked gain; re-engage
   to re-learn after changes. **Interstellar Auto** works the same way:
   learns, locks settings, switches off. Preset loads keep the
   locked gain and never switch either off. **Restore preset**
   resets everything to the selected preset's saved values.
   Individual **Auto match EQ** / **Auto suggest** buttons learn
   just their section the same way; **Remove reference** clears
   the reference (settings stay).
7. **A/B** against the reference (level-matched) to check your work.

- **Front End**: low cut (30 Hz default) + low-pass (GLow replacement:
  Gain / Cut Off / Resonance, wide open by default), with a live
  response curve.
- **Room Corrector**: one button, monitor-only 120 Hz notch,
  auto-bypassed during offline render — never prints.
- **Presets**: every factory preset targets -14 LUFS with a
  -1.0 dBTP ceiling; genre character lives in EQ/compression/
  drive. Target knob remains adjustable after loading.
- **Standalone**: Screenshot to Downloads, Check for updates,
  Reinstall / patch.
- **Knobs**: drag vertically, Shift for fine, double-click resets.
  The same manual is in the plugin (? Manual button).

- **Presets for all major genres** — header browser (prev/next,
  genre-grouped dropdown, save/delete). Factory library: Default/Flat,
  Spotify Ready, Metal + subgenres (Progressive, Slam, Deathcore,
  Death Metal, Technical Death Metal, Thrash, Black Metal, Doom/Sludge,
  Metalcore, Djent, Groove, Power, Symphonic, Nu Metal), Hardcore,
  Rock, Pop, Hip-Hop, EDM/Electronic, Country, Jazz, Classical,
  Acoustic/Folk, R&B/Soul, Punk, Indie, Cinematic/Orchestral,
  Podcast/Spoken Word. User presets are JSON files in
  `Documents/Mastering Reality/Presets` and capture every parameter
  (room corrector included). Preset = starting point; reference =
  target: Auto Match overrides preset EQ (Amount blends), Auto Suggest
  nudges compression from the preset. Loading a reference alone
  changes nothing.
- **Advisor (optional)** — how to use: press **Advisor** in the header,
  type a question (or leave blank for a general read), press **Ask
  advisor**. Needs Ollama running locally at 127.0.0.1:11434 (same
  setup as File Namer AI); model name is selectable and remembered.
  Off by default — no polling, no startup cost, contacts Ollama only
  when you ask. It advises from the measurements (curve difference,
  gain reduction, LUFS/true peak, settings, preset); it cannot hear
  your audio and never changes parameters itself. If Ollama isn't
  reachable it just says so; everything else works without it.
  Typing: click the question box first; if your DAW still eats
  keystrokes (spacebar starts playback), enable its
  send-all-keyboard-input-to-plugin option for this plugin
  (REAPER: right-click the plugin in the FX chain). Same applies
  to the preset-name and node value fields.

**Reality Shift Mode** (top-right toggle, on by default, remembered):
clever Reality Shift song-title section names — Fractured Match EQ,
Atomic Multiband Compressor, Elephant Glue + Soft Clip, Pineapple
Drive, Zero Oxygen Front End, Moonlight Room Corrector, Shattering
Limiter, Interstellar Auto, in a full space theme. Turn it off for
plain functional titles and a clean professional look based on
iZotope Ozone 12 Advanced: dark charcoal modules, restrained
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
