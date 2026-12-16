# Mastering Reality build status

- 21:07 EST — Build started. Scaffold reviewed; writing DSP core (filters, compressors, clipper, limiter, LUFS).
- 21:09 EST — DSP, loudness, analysis, editor UI, updater, installer written. Pushing for first CI compile.
- 21:12 EST — First CI compile: 2 errors (egui screenshot arg, process_mode location). Fixed, pushing again.
- 21:17 EST — CI compile SUCCESS (run 49906121271). Correction from Shawn: GLow is a low-pass filter (All Pass preset), GHi is high-pass. Swapped all-pass stage for adjustable low-pass defaulting open; rebuilding.
- 21:20 EST — GLow confirmed resonant low-pass (Gain/Cut Off/Resonance, gvst.uk); added resonance + gain controls, default open. GHi mention disregarded per Shawn. Rebuilding.
- 21:24 EST — CI success with final chain. Installer verified: PE32 NSIS, 5,347,269 bytes; standalone + VST3 PE32+ x86-64. Publishing v0.1.0.
- 21:24 EST — v0.1.0 PUBLISHED. Release asset download-back verified (PE32 NSIS, 5,347,269 bytes). Awaiting Shawn DAW test.
- 16:57 EST — v0.2.0 UI redesign started: custom knobs, vertical EQ faders, room on/off button only, high-end layout.
- 17:05 EST — v0.2.0 two-column build CI green; applying Shawn's mockup: three columns, curve graph, metallic knobs, glowing room power button.
- 17:08 EST — Shawn loves the mockup live displays; added GR strip with peak-hold in bridge, live front-end response curve, in-plugin Manual panel + README manual, 33ms repaint.
- 17:13 EST — v0.2.0 PUBLISHED. Installer 5,300,550 B PE32 NSIS, download-back verified. Awaiting Shawn screenshot/DAW test.
- 17:27 EST — v0.2.0 layout BROKEN in Shawn's DAW (overflow/overlap, 'Unusable'); he wants no scrolling. Root cause: bridge + column content wider than window, egui doesn't clip. v0.2.1: fixed 1380x900 pixel-budget layout, exact rects, ScrollArea removed.
- 17:30 EST — Shawn approved reference-aware compressor auto-suggest folded into v0.2.1: reference per-band dynamics (120/800/4000 crossovers) + crest-factor nudges, capped; no-reference behavior unchanged. Manual updated.
- 17:34 EST — v0.2.1 PUBLISHED (layout fix + reference-aware auto-suggest). CI green both commits; installer 5,289,449 B PE32 NSIS, download-back verified. Layout verified by construction only — Shawn screenshot is ground truth.
- 17:46 EST — v0.2.1 layout STILL BROKEN in Shawn's standalone screenshot (~1280px window, right column cut off, overlaps, pink full meters at silence). Root cause: assumed 1380x900 ≠ real window. v0.2.2: layout derived from actual window size (pure layout::compute, unit-tested at 8 sizes in CI), egui zoom auto-scale to fit, section clipping, silence = empty meters/"--" (Shared defaults were 0.0). Building.
- 17:53 EST — v0.2.2 PUBLISHED. CI green incl. layout tests (2 passed, 8 window sizes). Installer 5,291,876 B PE32 NSIS, download-back verified. Layout verified by headless tests + construction; Shawn screenshot remains ground truth.
- 18:02 EST — v0.2.2 PATCHED IN PLACE (Shawn: "Just patch the existing version", no 0.2.3): 2K/4K support — zoom cap 1.6 -> 2.6 so editor fills 2560x1440/3840x2160, layout tests extended to ten window sizes incl. 2K/4K (CI green, 2 tests passed). Release installer asset replaced (5,289,628 B PE32 NSIS, download-back verified), release notes updated to name the patch. Version unchanged.
