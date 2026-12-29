; Mastering Reality installer
!define APP_NAME "Mastering Reality"
!define APP_VERSION "0.2.5"
!define PUBLISHER "Shawn Rodis"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "MasteringReality-Setup-${APP_VERSION}.exe"
Unicode True
RequestExecutionLevel admin
; VERSIONINFO for the installer itself: an unsigned,
; versionless silent installer is a Defender heuristic.
VIProductVersion "0.2.5.0"
VIAddVersionKey "CompanyName" "Shawn Rodis"
VIAddVersionKey "FileDescription" "Mastering Reality setup"
VIAddVersionKey "FileVersion" "0.2.5"
VIAddVersionKey "LegalCopyright" "Copyright (c) Shawn Rodis"
VIAddVersionKey "ProductName" "Mastering Reality"
VIAddVersionKey "ProductVersion" "0.2.5"
SetCompressor /SOLID lzma

; Default install dir = standalone app; VST3 path chosen on components page via dir page 2
InstallDir "$PROGRAMFILES64\Mastering Reality"
InstallDirRegKey HKLM "Software\MasteringReality" "InstallDir"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
Var VST3Dir
Page custom VST3DirPage VST3DirLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ; Preserve a previously chosen VST3 folder (silent auto-update
  ; skips the directory pages, so this registry value is what
  ; keeps a custom VST3 path instead of resetting to default).
  ReadRegStr $VST3Dir HKLM "Software\MasteringReality" "VST3Dir"
  ${If} $VST3Dir == ""
    StrCpy $VST3Dir "$PROGRAMFILES64\Common Files\VST3"
  ${EndIf}
FunctionEnd

Function VST3DirPage
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 24u "Choose where to install the VST3 plugin. The standard folder is pre-filled; change it only if your DAW scans a different VST3 folder."
  Pop $1
  ${NSD_CreateDirRequest} 0 30u 75% 12u $VST3Dir
  Pop $2
  ${NSD_CreateBrowseButton} 77% 30u 23% 12u "Browse..."
  Pop $3
  ${NSD_OnClick} $3 VST3Browse
  nsDialogs::Show
FunctionEnd

Function VST3Browse
  nsDialogs::SelectFolderDialog "Select VST3 folder" $VST3Dir
  Pop $0
  ${If} $0 != error
    StrCpy $VST3Dir $0
  ${EndIf}
FunctionEnd

Function VST3DirLeave
  ; $2 holds the dir request control; read it back
  ${NSD_GetText} $2 $VST3Dir
FunctionEnd

Section "Mastering Reality (standalone + VST3)"
  SetOutPath "$INSTDIR"
  File "..\bundle\MasteringReality.exe"
  ; Named, versioned update helper (replaces the old hidden
  ; script helpers): the standalone copies it to its
  ; LocalAppData update cache and spawns it for updates and
  ; rollbacks; the pending-VST3 waiter below runs it too.
  File "..\bundle\MasteringRealityUpdateHelper.exe"
  Delete "$INSTDIR\MasteringReality.ico"
  Delete "$INSTDIR\MasteringReality-icon-v2.ico"
  Delete "$INSTDIR\MasteringReality-icon-v3.ico"
  Delete "$INSTDIR\MasteringReality-icon-v4.ico"
  Delete "$INSTDIR\MasteringReality-icon-v5.ico"
  File /oname=MasteringReality-icon-v6.ico "..\assets\icon.ico"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  ; Version where other tools can find it without running the
  ; app: the standard uninstall entry (DisplayVersion) plus a
  ; plain version.txt in the install folder. The silent
  ; auto-update runs this same section, so both stay current
  ; on every patch.
  FileOpen $1 "$INSTDIR\version.txt" w
  FileWrite $1 "${APP_VERSION}$\r$\n"
  FileClose $1
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "DisplayName" "${APP_NAME}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "Publisher" "${PUBLISHER}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "DisplayIcon" "$INSTDIR\MasteringReality-icon-v6.ico"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality" "NoRepair" 1
  WriteRegStr HKLM "Software\MasteringReality" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\MasteringReality" "VST3Dir" "$VST3Dir"
  CreateDirectory "$SMPROGRAMS\Mastering Reality"
  CreateShortcut "$SMPROGRAMS\Mastering Reality\Mastering Reality.lnk" "$INSTDIR\MasteringReality.exe" "" "$INSTDIR\MasteringReality-icon-v6.ico"
  CreateShortcut "$DESKTOP\Mastering Reality.lnk" "$INSTDIR\MasteringReality.exe" "" "$INSTDIR\MasteringReality-icon-v6.ico"

  ; Bust Windows icon cache: new icon filename above + shell refresh
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
  ; VST3 swap: never replace the file while a DAW has it
  ; loaded. Stage the new VST3 under the install dir, then
  ; rename it into place only if the old file renames away
  ; (a loaded DLL refuses). If it is locked, the standalone
  ; above has already updated; the staged swap is recorded
  ; in the registry, logged, and an elevated waiter completes
  ; it automatically once the DAW closes. The standalone
  ; also re-checks every minute as a backstop.
  CreateDirectory "$INSTDIR\pending-vst3"
  SetOutPath "$INSTDIR\pending-vst3"
  File "..\bundle\MasteringReality.vst3\Contents\x86_64-win\MasteringReality.vst3"
  CreateDirectory "$VST3Dir\MasteringReality.vst3\Contents\x86_64-win"
  StrCpy $0 "$VST3Dir\MasteringReality.vst3\Contents\x86_64-win\MasteringReality.vst3"
  ClearErrors
  ${If} ${FileExists} "$0"
    Rename "$0" "$0.old"
    IfErrors vst3_pending
  ${EndIf}
  ClearErrors
  Rename "$INSTDIR\pending-vst3\MasteringReality.vst3" "$0"
  IfErrors vst3_pending
  Delete "$0.old"
  DeleteRegValue HKLM "Software\MasteringReality" "PendingVST3"
  Goto vst3_done
  vst3_pending:
  ; Restore the old file if it was renamed but the new one
  ; could not move in (e.g. cross-volume custom VST3 dir);
  ; the waiter copies instead of renaming.
  ${IfNot} ${FileExists} "$0"
    ${If} ${FileExists} "$0.old"
      Rename "$0.old" "$0"
    ${EndIf}
  ${EndIf}
  WriteRegStr HKLM "Software\MasteringReality" "PendingVST3" "$0"
  FileOpen $1 "$INSTDIR\pending-vst3\pending-vst3.log" a
  FileWrite $1 "Pending VST3 swap staged: DAW has the plugin loaded or the target was locked. It completes automatically when the DAW closes.$\r$\n"
  FileClose $1
  ; Elevated waiter: the shipped helper exe, copied into
  ; pending-vst3 under its real name, polls the lock every
  ; 30 s for up to 7 days, copies the staged VST3 in, and
  ; clears the record. No generated script. If a previous
  ; waiter is still running from that copy, the copy fails
  ; and the running waiter completes the swap instead.
  ClearErrors
  CopyFiles /SILENT "$INSTDIR\MasteringRealityUpdateHelper.exe" "$INSTDIR\pending-vst3\MasteringRealityUpdateHelper.exe"
  IfErrors waiter_running
  FileOpen $1 "$INSTDIR\pending-vst3\pending-vst3.log" a
  FileWrite $1 "spawn: app=Mastering Reality context=pending-vst3-waiter exe=MasteringRealityUpdateHelper.exe pid=unknown flags=SW_HIDE parent_pid=installer args=[--pending-vst3-waiter MasteringReality.vst3 MasteringReality.vst3 pending-vst3.log]$\r$\n"
  FileClose $1
  ExecShell "" "$INSTDIR\pending-vst3\MasteringRealityUpdateHelper.exe" '--pending-vst3-waiter "$INSTDIR\pending-vst3\MasteringReality.vst3" "$0" "$INSTDIR\pending-vst3\pending-vst3.log"' SW_HIDE
  Goto vst3_done
  waiter_running:
  FileOpen $1 "$INSTDIR\pending-vst3\pending-vst3.log" a
  FileWrite $1 "Pending VST3 waiter already running; it will complete this swap.$\r$\n"
  FileClose $1
  vst3_done:
SectionEnd

Section "Uninstall"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\MasteringReality"
  Delete "$INSTDIR\version.txt"
  Delete "$INSTDIR\MasteringReality.exe"
  Delete "$INSTDIR\MasteringReality.ico"
  Delete "$INSTDIR\MasteringReality-icon-v2.ico"
  Delete "$INSTDIR\MasteringReality-icon-v3.ico"
  Delete "$INSTDIR\MasteringReality-icon-v4.ico"
  Delete "$INSTDIR\MasteringReality-icon-v5.ico"
  Delete "$INSTDIR\MasteringReality-icon-v6.ico"
  Delete "$INSTDIR\MasteringRealityUpdateHelper.exe"
  Delete "$INSTDIR\pending-vst3\MasteringReality.vst3"
  Delete "$INSTDIR\pending-vst3\MasteringRealityUpdateHelper.exe"
  Delete "$INSTDIR\pending-vst3\pending-vst3-swap.ps1"
  Delete "$INSTDIR\pending-vst3\pending-vst3.log"
  RMDir "$INSTDIR\pending-vst3"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Mastering Reality\Mastering Reality.lnk"
  RMDir "$SMPROGRAMS\Mastering Reality"
  Delete "$DESKTOP\Mastering Reality.lnk"
  ReadRegStr $VST3Dir HKLM "Software\MasteringReality" "VST3Dir"
  Delete "$VST3Dir\MasteringReality.vst3\Contents\x86_64-win\MasteringReality.vst3"
  RMDir "$VST3Dir\MasteringReality.vst3\Contents\x86_64-win"
  RMDir "$VST3Dir\MasteringReality.vst3\Contents"
  RMDir "$VST3Dir\MasteringReality.vst3"
  DeleteRegKey HKLM "Software\MasteringReality"
SectionEnd
