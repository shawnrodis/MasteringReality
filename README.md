# Mastering Reality

All-in-one mastering plugin (VST3 + standalone), space-themed, named as a
nod to the band Reality Shift. Built to replace a whole mastering chain
with one window — and to auto-dial the settings, leaving the fine-tuning
to you.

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

## Install

Run the installer from the latest release. The VST3 installs to the
standard `Common Files\VST3` folder (path selectable in the installer);
the standalone app installs alongside it.

## License

GPL-3.0. Unsigned personal project — Windows SmartScreen may warn on
first run ("More info" -> "Run anyway").

## v0.2.0

Editor redesign: custom rotary knobs (drag vertically, Shift for fine,
double-click resets), vertical EQ faders, meter bridge with big LUFS
readout, two-column layout. Room resonance corrector is now a plain
on/off button (fixed 120 Hz / -15 dB / Q 10, monitor-only).
