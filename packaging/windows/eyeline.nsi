; The installer for Windows. It needs no administrator: everything lies in the person's own folder.
; Made by scripts/windows.sh, which gives FOLDER (what is installed), VERSION, SIZE (in KB) and OUT. HAS_RUNTIME is given when
; Microsoft's C++ runtime is in FOLDER.
Unicode true
; Zlib makes the models a sixth smaller and is unpacked in seconds. Lzma gets hardly further with them, and is ten times slower.
SetCompressor zlib
!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh

Name "Eyeline"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Eyeline"
InstallDirRegKey HKCU "Software\Eyeline" "Folder"
BrandingText "Eyeline ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "Eyeline"
VIAddVersionKey FileDescription "Eyeline Setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright "Eyeline"

!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Eyeline"
!define RUNTIME_PAGE "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist"
!define MUI_ICON "${FOLDER}\eyeline.ico"
!define MUI_UNICON "${FOLDER}\eyeline.ico"
!define MUI_FINISHPAGE_TITLE "Eyeline is ready"
!define MUI_FINISHPAGE_TEXT "A small eye appears at the top of your screen. It first asks which AI it should use."
!define MUI_FINISHPAGE_RUN "$INSTDIR\eyeline-eye.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open Eyeline now"

!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE English

; Whatever is in the way is said before anything is changed.
Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Eyeline needs Windows 10 or 11 with 64 bits." /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  ; An older Eyeline gives its room back, but not before the new one has come.
  StrCpy $0 $INSTDIR 3
  ${DriveSpace} "$0" "/D=F /S=M" $1
  IntOp $2 ${SIZE} / 1024
  IntOp $2 $2 + 100
  ${If} $1 < $2
    MessageBox MB_OK|MB_ICONSTOP "Eyeline needs $2 MB on the disk $0, and only $1 MB are free. Make some room, then start this again." /SD IDOK
    SetErrorLevel 4
    Abort
  ${EndIf}
FunctionEnd

; Only the Eyeline of this folder, since Windows cannot replace a program that runs.
!macro CloseEyeline
  DetailPrint "Closing Eyeline"
  nsExec::Exec `powershell -NoProfile -Command "Get-Process eyeline-eye,eyeline-mind,eyeline -ErrorAction SilentlyContinue | Where-Object { $$_.Path -like '$INSTDIR\*' } | Stop-Process -Force"`
  Pop $0
  Sleep 400
!macroend

Section
  !insertmacro CloseEyeline
  SetOutPath "$INSTDIR"
  ; An older version may have had other files.
  RMDir /r "$INSTDIR\sound"
  File "${FOLDER}\*.*"
  File /r "${FOLDER}\sound"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Eyeline.lnk" "$INSTDIR\eyeline-eye.exe" "" "$INSTDIR\eyeline.ico"
  CreateShortcut "$DESKTOP\Eyeline.lnk" "$INSTDIR\eyeline-eye.exe" "" "$INSTDIR\eyeline.ico"
  WriteRegStr HKCU "Software\Eyeline" "Folder" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "Eyeline"
  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\eyeline.ico"
  WriteRegStr HKCU "${ENTRY}" "Publisher" "Eyeline"
  WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${ENTRY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${ENTRY}" "EstimatedSize" ${SIZE}
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1

!ifndef HAS_RUNTIME
  ; The ears and the eyes need Microsoft's C++ runtime, 14.40 or later. This program has 32 bits, so the folder has this name for it.
  StrCpy $3 0
  ${If} ${FileExists} "$WINDIR\Sysnative\msvcp140_1.dll"
  ${AndIf} ${FileExists} "$WINDIR\Sysnative\vcruntime140_1.dll"
    ClearErrors
    GetDLLVersion "$WINDIR\Sysnative\msvcp140.dll" $0 $1
    ${IfNot} ${Errors}
      IntOp $3 $0 & 0xFFFF
    ${EndIf}
  ${EndIf}
  ${If} $3 < 40
    MessageBox MB_YESNO|MB_ICONINFORMATION "Eyeline can speak, but not listen or follow your eyes yet: this computer lacks Microsoft's Visual C++ Redistributable, or has an old one.$\r$\n$\r$\nOpen Microsoft's page to get it? Choose the one for X64. It is free, and Windows asks for an administrator." /SD IDNO IDNO +2
    ExecShell "open" "${RUNTIME_PAGE}"
  ${EndIf}
!endif
SectionEnd

Section Uninstall
  !insertmacro CloseEyeline
  Delete "$SMPROGRAMS\Eyeline.lnk"
  Delete "$DESKTOP\Eyeline.lnk"
  ; By name, so that nothing of the person's goes that lies in the same folder.
  RMDir /r "$INSTDIR\sound"
  Delete "$INSTDIR\eyeline-eye.exe"
  Delete "$INSTDIR\eyeline-mind.exe"
  Delete "$INSTDIR\eyeline.exe"
  Delete "$INSTDIR\eyeline.ico"
  Delete "$INSTDIR\LICENSES.txt"
  Delete "$INSTDIR\msvcp140.dll"
  Delete "$INSTDIR\msvcp140_1.dll"
  Delete "$INSTDIR\vcruntime140.dll"
  Delete "$INSTDIR\vcruntime140_1.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${ENTRY}"
  DeleteRegKey HKCU "Software\Eyeline"
  ; Its choices and notes. Silently they stay.
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Also delete your choices and Eyeline's notes?" /SD IDNO IDNO keep
  RMDir /r "$PROFILE\.eyeline"
  keep:
SectionEnd
