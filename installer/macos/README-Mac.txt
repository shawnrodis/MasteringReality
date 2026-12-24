Mastering Reality for Mac (beta)

I own a Mac but I mix on Windows, so the Mac build is beta
and less field-tested than the Windows one. Same features:
analyzer, loudness, A/B reference, presets, the Ollama
advisor, and automatic updates through the standalone app.

Logic is not supported: Logic only loads AU plug-ins, and
this build is VST3 + standalone. It should work in VST3
hosts — Ableton Live, REAPER, Cubase, FL Studio, Studio
One, Bitwig, and the like.

Install
1. Open the DMG and drag "Mastering Reality.app" onto the
   Applications shortcut in the same window.
2. The VST3 does not go in Applications, and there is no
   standard drag target for plug-ins, so copy
   "MasteringReality.vst3" by hand into
   ~/Library/Audio/Plug-Ins/VST3/
   (Finder: Go > Go to Folder, paste that path, then drag
   the VST3 from the DMG window into the folder that opens.
   Create the VST3 folder if it does not exist. Then eject
   the DMG.)
3. The build is unsigned, so macOS will block it the first
   time. Either right-click the app and choose Open, or run
   this in Terminal:
     xattr -dr com.apple.quarantine "/Applications/Mastering Reality.app"
     xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/MasteringReality.vst3
4. Open the standalone once and allow microphone access if
   macOS asks (that is how it hears your audio input).
5. In your DAW, rescan plug-ins (or restart the DAW) and
   look for Mastering Reality in the VST3 list.

Updates: open the standalone app. It checks on opening and
every 6 hours while open, then downloads the DMG, verifies
it, mounts it, installs from it, and reopens itself —
standalone and VST3 together. The VST3 never updates
itself from inside a DAW.
If a new build crashes on its first launch, the next launch
restores the previous build automatically.
