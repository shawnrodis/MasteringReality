; Mastering Reality installer
!define APP_NAME "Mastering Reality"
!define APP_VERSION "0.2.3"
!define PUBLISHER "Shawn Rodis"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "MasteringReality-Setup-${APP_VERSION}.exe"
Unicode True
RequestExecutionLevel admin
SetCompressor /SOLID lzma

; Default install dir = standalone app; VST3 path chosen on components page via dir page 2
InstallDir "$PROGRAMFILES64\Mastering Reality"
InstallDirRegKey HKLM "Software\MasteringReality" "InstallDir"

!include "MUI2.nsh"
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
  Delete "$INSTDIR\MasteringReality.ico"
  Delete "$INSTDIR\MasteringReality-icon-v2.ico"
  Delete "$INSTDIR\MasteringReality-icon-v3.ico"
  Delete "$INSTDIR\MasteringReality-icon-v4.ico"
  Delete "$INSTDIR\MasteringReality-icon-v5.ico"
  File /oname=MasteringReality-icon-v6.ico "..\assets\icon.ico"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKLM "Software\MasteringReality" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\MasteringReality" "VST3Dir" "$VST3Dir"
  CreateDirectory "$SMPROGRAMS\Mastering Reality"
  CreateShortcut "$SMPROGRAMS\Mastering Reality\Mastering Reality.lnk" "$INSTDIR\MasteringReality.exe" "" "$INSTDIR\MasteringReality-icon-v6.ico"
  CreateShortcut "$DESKTOP\Mastering Reality.lnk" "$INSTDIR\MasteringReality.exe" "" "$INSTDIR\MasteringReality-icon-v6.ico"

  ; Bust Windows icon cache: new icon filename above + shell refresh
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
  SetOutPath "$VST3Dir\MasteringReality.vst3\Contents\x86_64-win"
  File "..\bundle\MasteringReality.vst3\Contents\x86_64-win\MasteringReality.vst3"
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\MasteringReality.exe"
  Delete "$INSTDIR\MasteringReality.ico"
  Delete "$INSTDIR\MasteringReality-icon-v2.ico"
  Delete "$INSTDIR\MasteringReality-icon-v3.ico"
  Delete "$INSTDIR\MasteringReality-icon-v4.ico"
  Delete "$INSTDIR\MasteringReality-icon-v5.ico"
  Delete "$INSTDIR\MasteringReality-icon-v6.ico"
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
