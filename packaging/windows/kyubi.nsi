; SPDX-FileCopyrightText: 2026 The Kyubi contributors
; SPDX-License-Identifier: GPL-3.0-or-later
;
; The Windows installer (D800), for one user and without an administrator:
;
;   %LOCALAPPDATA%\Programs\Kyubi    the program, its Tor helper, its licences
;   Start menu, Kyubi                its entry
;   HKCU\..\Uninstall\Kyubi          its line in Windows' list of apps
;   HKCU\..\AppUserModelId\Kyubi     its name and picture on notifications
;
; The first two are the places scripts/app-install.py uses. Installing again
; replaces the program. Accounts, messages and settings, which kyubi keeps
; elsewhere, are never touched, by the removal either.
;
; scripts/package.py runs makensis with
;   -DAPP=<directory of the program's files>  -DICO=<kyubi.ico>
;   -DVERSION=<text>  -DOUT=<file>  [-DURL=<source code>]
;
; Command line: /S asks nothing (exit code 2 when kyubi runs, or when a file
; could not be written), /D=<directory> installs elsewhere.

Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS Win10

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!include "x64.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"

!define NAME "Kyubi"
; kyubi_ui::notify::APP_ID, which the running program gives its window.
!define APP_ID "Kyubi"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kyubi"
!define APP_ID_KEY "Software\Classes\AppUserModelId\${APP_ID}"
!ifndef PKEY_AppUserModel_ID
  !define PKEY_AppUserModel_ID "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3},5"
!endif

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Kyubi"
; An update goes where the version before is.
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "Kyubi ${VERSION}"

VIProductVersion "0.0.0.0"
VIAddVersionKey "ProductName" "Kyubi"
VIAddVersionKey "FileDescription" "Kyubi Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "The Kyubi contributors"
VIAddVersionKey "LegalCopyright" "The Kyubi contributors, GPL-3.0-or-later"

!define MUI_ICON "${ICO}"
!define MUI_UNICON "${ICO}"
!define MUI_WELCOMEPAGE_TITLE "Install Kyubi"
!define MUI_WELCOMEPAGE_TEXT "Kyubi will be installed for your user account. No administrator is needed.$\r$\n$\r$\nIf Kyubi is installed already, this updates it. Your accounts, messages and settings stay as they are.$\r$\n$\r$\nVersion ${VERSION}"
!define MUI_FINISHPAGE_TITLE "Kyubi is installed"
!define MUI_FINISHPAGE_TEXT "You find it in the Start menu."
!define MUI_FINISHPAGE_RUN "$INSTDIR\kyubi.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Kyubi"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "This removes the Kyubi program. Your accounts, messages and settings stay on this computer, in $APPDATA\kyubi and $LOCALAPPDATA\kyubi, in case you install Kyubi again."

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Each file of the program, once.
!macro EachFile DO
  !insertmacro ${DO} "kyubi.exe"
  !insertmacro ${DO} "kyubi-decoder.exe"
  !insertmacro ${DO} "kyubi-player.exe"
  !insertmacro ${DO} "kyubi-tor.exe"
  !insertmacro ${DO} "commit"
  !insertmacro ${DO} "kyubi.png"
  !insertmacro ${DO} "LICENSE.txt"
  !insertmacro ${DO} "THIRD-PARTY.txt"
!macroend

; What scripts/app-install.py leaves beside the program.
!macro DeleteOfAppInstall
  Delete "$INSTDIR\SHA256SUMS"
  Delete "$INSTDIR\kyubi.pdb"
  Delete "$INSTDIR\kyubi_decoder.pdb"
  Delete "$INSTDIR\kyubi_player.pdb"
  Delete "$INSTDIR\kyubi_tor.pdb"
  ; It knows this one directory. Elsewhere such names are the user's own.
  ${If} $INSTDIR == "$LOCALAPPDATA\Programs\Kyubi"
    RMDir /r "$INSTDIR\previous"
    RMDir /r "$INSTDIR\old"
  ${EndIf}
!macroend

; A key that says what opens a kind of link, where that is the program
; removed here. Kyubi writes them itself, where its settings say so (D712,
; crates/kyubi/src/links/windows.rs); another program's stay.
!macro DeleteLinkClass CLASS
  ReadRegStr $R0 HKCU "Software\Classes\${CLASS}\shell\open\command" ""
  StrCpy $R1 '"$INSTDIR\kyubi.exe" '
  StrLen $R2 $R1
  StrCpy $R0 $R0 $R2
  ${If} $R0 == $R1
    DeleteRegKey HKCU "Software\Classes\${CLASS}"
    StrCpy $R3 1
  ${EndIf}
!macroend

!macro DeleteLinkTypes
  !insertmacro DeleteLinkClass "matrix"
  !insertmacro DeleteLinkClass "kyubi"
  StrCpy $R3 0
  !insertmacro DeleteLinkClass "Kyubi.Link"
  ; These two lead to Kyubi.Link and hold no path of their own.
  ${If} $R3 == 1
    DeleteRegValue HKCU "Software\RegisteredApplications" "Kyubi"
    DeleteRegKey HKCU "Software\Kyubi\Capabilities"
    DeleteRegKey /ifempty HKCU "Software\Kyubi"
  ${EndIf}
!macroend

; Windows refuses to write a program that runs. A virus scanner may hold a
; file for a moment, so a silent run tries for five seconds.
!macro WaitWhileRunning UN
  Function ${UN}WaitWhileRunning
    StrCpy $R1 0
    again:
    StrCpy $R0 0
    !insertmacro CheckFree "kyubi.exe"
    !insertmacro CheckFree "kyubi-decoder.exe"
    !insertmacro CheckFree "kyubi-player.exe"
    !insertmacro CheckFree "kyubi-tor.exe"
    ${If} $R0 == 0
      Return
    ${EndIf}
    ${If} ${Silent}
      IntOp $R1 $R1 + 1
      ${If} $R1 > 5
        SetErrorLevel 2
        Quit
      ${EndIf}
      Sleep 1000
      Goto again
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Kyubi is running. Close it, then choose Retry." IDRETRY again
    SetErrorLevel 2
    Quit
  FunctionEnd
!macroend

!macro CheckFree NAME
  ${If} ${FileExists} "$INSTDIR\${NAME}"
    ClearErrors
    FileOpen $R2 "$INSTDIR\${NAME}" a
    ${If} ${Errors}
      StrCpy $R0 1
    ${Else}
      FileClose $R2
    ${EndIf}
  ${EndIf}
!macroend

!insertmacro WaitWhileRunning ""
!insertmacro WaitWhileRunning "un."

; Name the shortcut's application, so that a pinned Start menu entry and the
; running window are one button on the taskbar.
Function NameShortcut
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("$SMPROGRAMS\Kyubi.lnk",2)'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r3'
        System::Call '*(&t64 "${APP_ID}")p.r5'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,&i4 $5)p.r4'
        ${IPropertyStore::SetValue} $2 '($3,$4)'
        ${IPropertyStore::Commit} $2 ""
        System::Free $3
        System::Free $4
        System::Free $5
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("$SMPROGRAMS\Kyubi.lnk",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
FunctionEnd

; The icon's own menu, which kyubi writes at each start (D1341). Windows keeps
; it by the application's name and not by the program.
Function un.DeleteIconMenu
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_DestinationList} ${IID_ICustomDestinationList} r0 ""
  ${If} $0 P<> 0
    ${ICustomDestinationList::DeleteList} $0 '("${APP_ID}")'
    ${IUnknown::Release} $0 ""
  ${EndIf}
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Kyubi needs a 64-bit Windows 10 or later." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

!macro Unpack NAME
  File "${APP}\${NAME}"
!macroend

!macro PutInPlace NAME
  Delete "$INSTDIR\${NAME}"
  Rename "$INSTDIR\kyubi-new\${NAME}" "$INSTDIR\${NAME}"
!macroend

!macro DeleteFile NAME
  Delete "$INSTDIR\${NAME}"
!macroend

Section
  Call WaitWhileRunning
  ; Every file is written before the first is replaced, so a full disk leaves
  ; the version before as it was.
  RMDir /r "$INSTDIR\kyubi-new"
  ClearErrors
  SetOutPath "$INSTDIR\kyubi-new"
  !insertmacro EachFile Unpack
  SetOutPath "$INSTDIR"
  ${If} ${Errors}
    RMDir /r "$INSTDIR\kyubi-new"
    SetErrorLevel 2
    Abort "The files could not be written. Nothing was changed."
  ${EndIf}
  !insertmacro EachFile PutInPlace
  ${If} ${Errors}
    SetErrorLevel 2
    Abort "The program's files could not be replaced. Close Kyubi and run this again."
  ${EndIf}
  RMDir "$INSTDIR\kyubi-new"
  !insertmacro DeleteOfAppInstall
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; The working directory of a shortcut is $OUTDIR: the user's own, so that
  ; kyubi does not keep its program's directory in use.
  SetOutPath "$PROFILE"
  CreateShortCut "$SMPROGRAMS\Kyubi.lnk" "$INSTDIR\kyubi.exe" "" "$INSTDIR\kyubi.exe" 0 SW_SHOWNORMAL "" "Chat on Matrix with several accounts"
  Call NameShortcut

  WriteRegStr HKCU "${APP_ID_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${APP_ID_KEY}" "IconUri" "$INSTDIR\kyubi.png"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\kyubi.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "The Kyubi contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  !ifdef URL
    WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${URL}"
  !endif
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  Call un.WaitWhileRunning
  !insertmacro EachFile DeleteFile
  !insertmacro DeleteOfAppInstall
  RMDir /r "$INSTDIR\kyubi-new"
  Delete "$INSTDIR\uninstall.exe"
  ; Only when empty: a file of the user's own stays.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Kyubi.lnk"
  Call un.DeleteIconMenu
  DeleteRegKey HKCU "${APP_ID_KEY}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  !insertmacro DeleteLinkTypes
SectionEnd
