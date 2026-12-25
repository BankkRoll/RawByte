; The Windows installer and uninstaller of Rawbyte: one page, the progress and a last page.
;
; `tauri build` fills in the double braces and writes the files without a path beside this one. It
; replaces the template of the Tauri CLI. After an update of the CLI, compare it with
; crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi in https://github.com/tauri-apps/tauri.
; Last compared with version 2.13.1.
;
; Switches: /S shows nothing, /P shows only the progress, /R starts the app afterwards, /ARGS passes
; the rest of the line to it, /UPDATE comes from the updater, /NS creates no shortcuts and /D=<folder>
; chooses the folder. /D must be the last one. The uninstaller knows /S and /P, and with them it
; always keeps the data.

Target {{installer_target}}
Unicode {{unicode}}
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID "{{compression}}"

{{#if signed_plugins_path}}
!addplugindir "{{signed_plugins_path}}"
{{else}}
{{#each additional_plugins_paths}}
!addplugindir "{{this}}"
{{/each}}
{{/if}}

!define INSTALLER "{{tauri_dir}}\installer"
!define MANUFACTURER "{{manufacturer}}"
!define PRODUCTNAME "{{product_name}}"
!define VERSION "{{version}}"
!define HOMEPAGE "{{homepage}}"
!define INSTALLMODE "{{install_mode}}"
!define MAINBINARYNAME "{{main_binary_name}}"
!define BUNDLEID "{{bundle_id}}"
!define ARCH "{{arch}}"
!define INSTALLWEBVIEW2MODE "{{install_webview2_mode}}"
!define WEBVIEW2INSTALLERARGS "{{webview2_installer_args}}"
!define WEBVIEW2BOOTSTRAPPERPATH "{{webview2_bootstrapper_path}}"
!define WEBVIEW2INSTALLERPATH "{{webview2_installer_path}}"
!define MINIMUMWEBVIEW2VERSION "{{minimum_webview2_version}}"
!define STARTMENUFOLDER ""
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUKEY "Software\${MANUFACTURER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCTNAME}"
!define APP "$INSTDIR\${MAINBINARYNAME}.exe"
!define ENGINE "$INSTDIR\rawbyte-engine.exe"

!if "${INSTALLMODE}" != "currentUser"
  !error "This installer works for the current user only."
!endif

!include FileFunc.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include WordFunc.nsh
!include x64.nsh
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"
!include "${INSTALLER}\window.nsh"

; The files of the Tauri CLI read these.
Var PassiveMode
Var UpdateMode
Var NoShortcutMode
Var AppStartMenuFolder
Var WixUninstallKey
Var OldMainBinaryName

!include "console.nsh"
!include "context.nsh"
!include "process.nsh"
!include "shell.nsh"
!include "shortcuts.nsh"

Var ExistingVersion
; "install", "update", "repair" or "older"
Var Task
Var FolderText
Var DesktopCheck
Var WantsDesktop
Var IsDone
; The choices of the uninstaller: the control of each, and 1 when it was ticked
Var SettingsCheck
Var SecretsCheck
Var AuthorityCheck
Var ProjectsCheck
Var RemovesSettings
Var RemovesSecrets
Var RemovesAuthority
Var RemovesProjects
Var Top
; The folder of the projects, short enough for a label
Var ProjectsText
; What the uninstaller could not remove
Var Problems

Name "${PRODUCTNAME}"
Caption "${PRODUCTNAME} Setup"
UninstallCaption "Uninstall ${PRODUCTNAME}"
OutFile "{{out_file}}"
BrandingText " "
RequestExecutionLevel user
AllowRootDirInstall false
AllowSkipFiles off
AutoCloseWindow true
ShowInstDetails nevershow
ShowUninstDetails nevershow
InstProgressFlags smooth
Icon "{{installer_icon}}"
UninstallIcon "{{uninstaller_icon}}"

VIProductVersion "{{version_with_build}}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME} Setup"
VIAddVersionKey "LegalCopyright" "{{copyright}}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

{{#if uninstaller_sign_cmd}}
!uninstfinalize '{{uninstaller_sign_cmd}}'
{{/if}}

Page custom StartPage StartPageLeave
Page instfiles "" InstallProgress
Page custom DonePage DonePageLeave

UninstPage custom un.StartPage un.StartPageLeave
UninstPage instfiles "" un.Progress
UninstPage custom un.DonePage

LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"

; The files of the Tauri CLI put the name in this place themselves.
!define NAME_PLACE "\{{product_name}}"
LangString appRunning ${LANG_ENGLISH} "${NAME_PLACE} is running. Close it and try again."
LangString appRunningOkKill ${LANG_ENGLISH} "${NAME_PLACE} is running. Tests that run now stop when it closes.$\n$\nClose it now?"
LangString noPermissionToCloseApp ${LANG_ENGLISH} "${NAME_PLACE} runs with more rights than this program and cannot be closed from here. Close it and try again."
LangString failedToKillApp ${LANG_ENGLISH} "${NAME_PLACE} could not be closed. Close it and try again."
LangString installingWebview2 ${LANG_ENGLISH} "Installing Microsoft Edge WebView2"
LangString webview2Downloading ${LANG_ENGLISH} "Downloading Microsoft Edge WebView2"
LangString webview2DownloadSuccess ${LANG_ENGLISH} "Microsoft Edge WebView2 was downloaded"
LangString webview2DownloadError ${LANG_ENGLISH} "Microsoft Edge WebView2 could not be downloaded: $Webview2DownloadResult"
LangString webview2InstallSuccess ${LANG_ENGLISH} "Microsoft Edge WebView2 was installed"
LangString webview2InstallError ${LANG_ENGLISH} "Microsoft Edge WebView2 could not be installed. Code: $Webview2InstallExitCode"
LangString webview2AbortError ${LANG_ENGLISH} "${PRODUCTNAME} needs Microsoft Edge WebView2, which could not be installed. Check the internet connection and start this program again."

!insertmacro DefineOpenWindow "" 432
!insertmacro DefineOpenWindow "un." 624

Function .onGUIInit
  Call OpenWindow
FunctionEnd

Function un.onGUIInit
  Call un.OpenWindow
FunctionEnd

; Ends the program with an exit code and a message that also reaches a console.
!macro Refuse message
  ${If} ${Silent}
    !insertmacro WriteErrorToConsole "${message}$\n"
  ${Else}
    MessageBox MB_ICONSTOP "${message}"
  ${EndIf}
  SetErrorLevel 1
  Quit
!macroend
!define Refuse "!insertmacro Refuse"

; Sets $R0 to 1 while Windows runs the program: it does not open one for writing then.
!macro IsRunning program
  StrCpy $R0 0
  ${If} ${FileExists} "${program}"
    ClearErrors
    FileOpen $R1 "${program}" a
    ${If} ${Errors}
      StrCpy $R0 1
    ${Else}
      FileClose $R1
    ${EndIf}
  ${EndIf}
!macroend

; SECURITY: a silent run must not end a test that somebody is running. The updater closes the app
; itself before it starts this program.
!macro RefuseWhileRunning
  ${If} ${Silent}
  ${AndIf} $UpdateMode <> 1
    !insertmacro IsRunning "${APP}"
    ${If} $R0 = 1
      ${Refuse} "${PRODUCTNAME} is running. Close it and try again."
    ${EndIf}
  ${EndIf}
!macroend

; Closes the app and ends the engine, which goes on for about a minute without an app.
;
; IMPORTANT: the engine is never ended by force, because it could be writing to a project. It ends
; only when it agrees, and only its answer 0 lets this program go on.
!macro CloseApp
  !insertmacro CheckIfAppIsRunning "${APP}" "${PRODUCTNAME}"
  !insertmacro IsRunning "${ENGINE}"
  ${If} $R0 = 1
    DetailPrint "Waiting until ${PRODUCTNAME} has saved everything"
    StrCpy $R2 0
    ${Do}
      nsExec::Exec /TIMEOUT=25000 '"${ENGINE}" --quit "$LOCALAPPDATA\${BUNDLEID}\engine"'
      Pop $R0
      ${If} $R0 == 1
        ; The app has just closed, and the engine has not noticed yet.
        IntOp $R2 $R2 + 1
      ${ElseIf} $R0 == 3
        ; It is ending, but needs more than its 20 seconds.
        IntOp $R2 $R2 + 5
      ${Else}
        ${ExitDo}
      ${EndIf}
      ${If} $R2 >= 15
        ${ExitDo}
      ${EndIf}
      Sleep 1000
    ${Loop}
    ${If} $R0 == 4
      ${Refuse} "${PRODUCTNAME} is still working on a test. Nothing was changed. Open ${PRODUCTNAME}, stop the work or let it finish, and try again."
    ${ElseIf} $R0 != 0
      ${Refuse} "The engine of ${PRODUCTNAME} did not end. Nothing was changed. Close ${PRODUCTNAME}, wait a minute and try again."
    ${EndIf}
    ; An engine that was already ending can hold its file for some seconds more.
    StrCpy $R2 0
    ${Do}
      !insertmacro IsRunning "${ENGINE}"
      ${If} $R0 = 0
        ${ExitDo}
      ${EndIf}
      ${If} $R2 >= 20
        ${Refuse} "Another program uses the files of ${PRODUCTNAME}. Nothing was changed. Close it and try again."
      ${EndIf}
      Sleep 500
      IntOp $R2 $R2 + 1
    ${Loop}
  ${EndIf}
!macroend

; ------------------------------------------------------------------------------
; Installer
; ------------------------------------------------------------------------------

Function .onInit
  !if "${ARCH}" == "arm64"
    ${IfNot} ${IsNativeARM64}
      ${Refuse} "This file is for computers with an ARM64 processor. Download the file for x64."
    ${EndIf}
  !else
    ${IfNot} ${RunningX64}
      ${Refuse} "${PRODUCTNAME} needs a 64-bit version of Windows."
    ${EndIf}
  !endif
  ${IfNot} ${AtLeastWin10}
    ${Refuse} "${PRODUCTNAME} needs Windows 10 or later."
  ${EndIf}

  !insertmacro SetContext
  ${GetParameters} $R1
  ClearErrors
  ${GetOptions} $R1 "/P" $R0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R1 "/NS" $R0
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R1 "/UPDATE" $R0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  StrCpy $WantsDesktop 0
  StrCpy $Task "install"
  ReadRegStr $ExistingVersion HKCU "${UNINSTKEY}" "DisplayVersion"
  ReadRegStr $R0 HKCU "${UNINSTKEY}" "UninstallString"
  ${If} $R0 != ""
    ; The path without its quotation marks
    StrCpy $R0 $R0 -1 1
    ${GetParent} $R0 $R0
    ${If} $INSTDIR == ""
      StrCpy $INSTDIR $R0
    ${EndIf}
    nsis_tauri_utils::SemverCompare "${VERSION}" "$ExistingVersion"
    Pop $R0
    ${If} $R0 = -1
      StrCpy $Task "older"
    ${ElseIf} $R0 = 0
      StrCpy $Task "repair"
    ${Else}
      StrCpy $Task "update"
    ${EndIf}
  ${EndIf}
  ${If} $INSTDIR == ""
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${PRODUCTNAME}"
  ${EndIf}

  ; An older version can have weaknesses that are already fixed, so no switch overrides this.
  ${If} $Task == "older"
    ${If} ${Silent}
    ${OrIf} $PassiveMode = 1
    ${OrIf} $UpdateMode = 1
      ${Refuse} "${PRODUCTNAME} $ExistingVersion is installed. This is the older version ${VERSION}, and nothing was changed."
    ${EndIf}
  ${EndIf}
  !insertmacro RefuseWhileRunning
FunctionEnd

Function StartPage
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  ${If} $Task == "older"
    !insertmacro StartPage "A newer version is installed"
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 120 $TextFont QUIET "${PRODUCTNAME} $ExistingVersion is on this computer. This program contains the older version ${VERSION} and changes nothing.$\r$\n$\r$\nTo go back anyway, uninstall ${PRODUCTNAME} first. Your projects stay."
    !insertmacro Buttons "" "Close"
    nsDialogs::Show
    Return
  ${EndIf}

  ${If} $Task == "update"
    !insertmacro StartPage "Update ${PRODUCTNAME}"
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 60 $TextFont QUIET "Version $ExistingVersion becomes version ${VERSION}. Projects, settings and passwords stay as they are."
  ${ElseIf} $Task == "repair"
    !insertmacro StartPage "Repair ${PRODUCTNAME}"
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 60 $TextFont QUIET "Version ${VERSION} is already installed. Its program files are written again. Projects, settings and passwords stay as they are."
  ${Else}
    !insertmacro StartPage "Install ${PRODUCTNAME}"
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 60 $TextFont QUIET "Version ${VERSION}, for your account only. It needs no administrator rights and changes no proxy or certificate setting."
  ${EndIf}
  ${Text} ${MARGIN} 216 ${CONTENT_WIDTH} 20 $TextFont TEXT "Folder"
  ${Shorten} "$INSTDIR" 47 $R5
  ${Text} ${MARGIN} 238 376 40 $TextFont QUIET "$R5"
  StrCpy $FolderText $R0

  ${If} $Task == "install"
    ${Place} 428 234 100 28
    ${NSD_CreateButton} $R1 $R2 $R3 $R4 "C&hange"
    Pop $R0
    SendMessage $R0 ${WM_SETFONT} $TextFont 0
    ${Paint} $R0 TEXT BACK
    ${If} $Colors == "dark"
      System::Call 'uxtheme::SetWindowTheme(p R0, w "DarkMode_Explorer", p 0)'
    ${EndIf}
    ${NSD_OnClick} $R0 ChangeFolder
    ${If} $NoShortcutMode <> 1
      ${Check} 294 24 "Add a shortcut to the &desktop" $DesktopCheck
    ${EndIf}
    !insertmacro Buttons "&Install" "Cancel"
  ${ElseIf} $Task == "update"
    !insertmacro Buttons "&Update" "Cancel"
  ${Else}
    !insertmacro Buttons "&Repair" "Cancel"
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function ChangeFolder
  Pop $R0
  nsDialogs::SelectFolderDialog "Choose where to put the ${PRODUCTNAME} folder" "$INSTDIR"
  Pop $R0
  ${If} $R0 != "error"
    ${GetFileName} $R0 $R1
    ${If} $R1 != "${PRODUCTNAME}"
      ; The root of a disk already ends with a backslash.
      StrCpy $R1 $R0 1 -1
      ${If} $R1 == "\"
        StrCpy $R0 $R0 -1
      ${EndIf}
      StrCpy $R0 "$R0\${PRODUCTNAME}"
    ${EndIf}
    StrCpy $INSTDIR $R0
    ${Shorten} "$INSTDIR" 47 $R5
    ${NSD_SetText} $FolderText $R5
  ${EndIf}
FunctionEnd

Function StartPageLeave
  ${If} $DesktopCheck != ""
    ${NSD_GetState} $DesktopCheck $WantsDesktop
  ${EndIf}
FunctionEnd

Function InstallProgress
  !insertmacro ShowProgress "Installing ${PRODUCTNAME}"
FunctionEnd

!include "webview2.nsh"

Section Install
  !insertmacro CloseApp
  SetOutPath $INSTDIR

  File "{{main_binary_path}}"
  {{#each resources_dirs}}
  CreateDirectory "$INSTDIR\\{{this}}"
  {{/each}}
  {{#each resources}}
  File /a "/oname={{this.[1]}}" "{{no-escape @key}}"
  {{/each}}
  {{#each binaries}}
  File /a "/oname={{this}}" "{{no-escape @key}}"
  {{/each}}
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ReadRegStr $OldMainBinaryName HKCU "${UNINSTKEY}" "MainBinaryName"
  ${If} $OldMainBinaryName != ""
  ${AndIf} $OldMainBinaryName != "${MAINBINARYNAME}.exe"
    Delete "$INSTDIR\$OldMainBinaryName"
  ${EndIf}

  WriteRegStr HKCU "${MANUPRODUCTKEY}" "" $INSTDIR
  WriteRegStr HKCU "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"${APP}"'
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTKEY}" "URLInfoAbout" "${HOMEPAGE}"
  WriteRegStr HKCU "${UNINSTKEY}" "HelpLink" "${HOMEPAGE}"
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" {{estimated_size}}

  Call CreateOrUpdateStartMenuShortcut
  ${If} $WantsDesktop = 1
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}
SectionEnd

; Only a missing WebView2 ends the section early. The progress page has no room for its message.
Function .onInstFailed
  ${Refuse} "$(webview2AbortError)"
FunctionEnd

Function .onInstSuccess
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetParameters} $R1
    ClearErrors
    ${GetOptions} $R1 "/R" $R0
    ${IfNot} ${Errors}
      ${GetOptions} $R1 "/ARGS" $R0
      nsis_tauri_utils::RunAsUser "${APP}" "$R0"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function DonePage
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  StrCpy $IsDone 1
  !insertmacro StartPage "${PRODUCTNAME} is ready"
  ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 60 $TextFont QUIET "Version ${VERSION} is installed. You find it in the Start menu. To uninstall it, open the Windows settings and choose Apps."
  !insertmacro Buttons "&Open ${PRODUCTNAME}" "Close"
  nsDialogs::Show
FunctionEnd

Function DonePageLeave
  nsis_tauri_utils::RunAsUser "${APP}" ""
FunctionEnd

Function .onUserAbort
  ${If} $IsDone = 1
    ; "Close" on the last page is a success, not a cancelled installation.
    SetErrorLevel 0
  ${EndIf}
FunctionEnd

; ------------------------------------------------------------------------------
; Uninstaller
; ------------------------------------------------------------------------------

!include "${INSTALLER}\leftovers.nsh"

Function un.onInit
  !insertmacro SetContext
  ; Every path that is deleted begins with one of these. An empty one would point to the root.
  ${If} $INSTDIR == ""
  ${OrIf} $PROFILE == ""
  ${OrIf} $APPDATA == ""
  ${OrIf} $LOCALAPPDATA == ""
    ${Refuse} "Windows does not name the folders of this account, so nothing was removed."
  ${EndIf}
  ${GetParameters} $R1
  ClearErrors
  ${GetOptions} $R1 "/P" $R0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  !insertmacro RefuseWhileRunning
FunctionEnd

; Adds one choice to the page when there is something to remove.
!macro Choice count height words out
  StrCpy ${out} ""
  ${If} ${count} > 0
    ${Check} $Top ${height} "${words}" ${out}
    IntOp $Top $Top + ${height}
    IntOp $Top $Top + 12
  ${EndIf}
!macroend

Function un.StartPage
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  Call un.FindLeftovers
  ${Shorten} "${PROJECTS}" 42 $ProjectsText
  !insertmacro StartPage "Uninstall ${PRODUCTNAME}"
  ${If} "$SkippedFolder" != ""
    ${Shorten} "$SkippedFolder" 60 $R5
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 50 $TextFont QUIET "Only what you tick is deleted with the program, for good. This folder is a link or cannot be read, so it stays in any case:$\r$\n$R5"
  ${ElseIf} "$HasSettings$SecretCount$AuthorityCount$ProjectCount" == "0000"
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 60 $TextFont QUIET "The program is removed. It left no projects, settings, passwords or certificate in this account."
  ${Else}
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 44 $TextFont QUIET "The program is removed and your data stays. Tick only what should be deleted as well. This cannot be undone."
  ${EndIf}
  StrCpy $Top 200
  !insertmacro Choice $HasSettings 60 "&Settings$\r$\nAppearance, AI setup and the scopes you confirmed. A project that stays asks for its scope again." $SettingsCheck
  !insertmacro Choice $SecretCount 78 "Pass&words and keys in Windows ($SecretCount)$\r$\nLogins, API keys and saved project keys. Encrypted projects then open only with their passphrase or recovery key, and without either never." $SecretsCheck
  !insertmacro Choice $AuthorityCount 78 "&Certificate for HTTPS capture$\r$\nWindows asks you to confirm. Its key is deleted too. In Firefox, Java and on other devices, remove the certificate yourself." $AuthorityCheck
  !insertmacro Choice $ProjectCount 78 "&Projects ($ProjectCount) in $ProjectsText$\r$\nAll traffic, findings and evidence in them, for good and not into the Recycle Bin. Projects in other folders stay." $ProjectsCheck
  !insertmacro Buttons "&Uninstall" "Cancel"
  nsDialogs::Show
FunctionEnd

!macro ReadChoice control out
  StrCpy ${out} 0
  ${If} ${control} != ""
    ${NSD_GetState} ${control} ${out}
  ${EndIf}
!macroend

Function un.StartPageLeave
  !insertmacro ReadChoice $SettingsCheck $RemovesSettings
  !insertmacro ReadChoice $SecretsCheck $RemovesSecrets
  !insertmacro ReadChoice $AuthorityCheck $RemovesAuthority
  !insertmacro ReadChoice $ProjectsCheck $RemovesProjects
  ${If} $RemovesProjects = 1
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "Delete the projects ($ProjectCount) in ${PROJECTS} for good?$\n$\nThey can be the only evidence of your tests. Nobody can bring them back." /SD IDNO IDYES agreed
      Abort
    agreed:
  ${EndIf}
FunctionEnd

Function un.Progress
  !insertmacro ShowProgress "Uninstalling ${PRODUCTNAME}"
FunctionEnd

!macro Report words
  StrCpy $Problems "$Problems${words}$\r$\n$\r$\n"
!macroend

Section Uninstall
  ; AutoCloseWindow is only for the installer.
  SetAutoClose true
  !insertmacro CloseApp

  Delete "${APP}"
  ${If} ${FileExists} "${APP}"
    ${Refuse} "${PRODUCTNAME} could not be removed, because another program uses its files. Restart Windows and try again. Your data was not touched."
  ${EndIf}
  {{#each binaries}}
  Delete "$INSTDIR\\{{this}}"
  {{/each}}
  {{#each resources}}
  Delete "$INSTDIR\\{{this.[1]}}"
  {{/each}}
  Delete "$INSTDIR\uninstall.exe"
  ; Works only when nothing else is in it, so files of the person stay.
  RMDir "$INSTDIR"

  !insertmacro DeleteAppUserModelId
  !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "${APP}"
  Pop $R0
  ${If} $R0 = 1
    !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  ${EndIf}
  !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "${APP}"
  Pop $R0
  ${If} $R0 = 1
    !insertmacro UnpinShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
    Delete "$DESKTOP\${PRODUCTNAME}.lnk"
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTKEY}"
  DeleteRegKey HKCU "${MANUPRODUCTKEY}"
  DeleteRegKey /ifempty HKCU "${MANUKEY}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"

  ; The certificate comes first, because everything on this computer trusts it.
  ${If} $RemovesAuthority = 1
    DetailPrint "Removing the certificate"
    Call un.RemoveAuthorities
    ${If} $AuthorityCount > 0
      !insertmacro Report "Windows can still trust the certificate. Its key is deleted, so it cannot be used. To remove it, open certmgr.msc and look for $\"Rawbyte Local Authority$\" under Trusted Root Certification Authorities."
    ${EndIf}
  ${EndIf}
  ${If} $RemovesProjects = 1
    DetailPrint "Deleting projects"
    !insertmacro VisitProjects 1
    ${If} $ProjectCount > 0
      ${Shorten} "${PROJECTS}" 60 $R5
      !insertmacro Report "Some projects could not be deleted completely. Look in:$\r$\n$R5"
    ${EndIf}
  ${EndIf}
  ${If} $RemovesSecrets = 1
    DetailPrint "Deleting passwords and keys"
    Push 1
    Call un.VisitSecrets
    ${If} $SecretCount > 0
      !insertmacro Report "Some passwords could not be deleted. Open Credential Manager in Windows and look for names that begin with ${SECRETS}."
    ${EndIf}
  ${EndIf}
  ${If} $RemovesSettings = 1
    DetailPrint "Deleting settings"
    Push 1
    Call un.VisitSettings
    ${If} $HasSettings = 1
      !insertmacro Report "Some settings could not be deleted. Look for the folder ${BUNDLEID} in %APPDATA% and %LOCALAPPDATA%."
    ${EndIf}
  ${EndIf}
SectionEnd

Function un.DonePage
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  StrCpy $IsDone 1
  ${If} $Problems == ""
    !insertmacro StartPage "${PRODUCTNAME} is uninstalled"
    Call un.FindLeftovers
    ${If} $SkippedFolder != ""
      ${Shorten} "$SkippedFolder" 60 $R5
      ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 100 $TextFont QUIET "This folder is a link or cannot be read, so it is still there. It can contain live passwords and private traffic:$\r$\n$R5"
    ${ElseIf} $ProjectCount > 0
      ${Shorten} "${PROJECTS}" 60 $R5
      ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 120 $TextFont QUIET "Your projects are still here:$\r$\n$R5$\r$\n$\r$\nThey can contain live passwords and private traffic, so do not leave them there for long."
    ${ElseIf} "$HasSettings$SecretCount$AuthorityCount" == "000"
      ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 100 $TextFont QUIET "Nothing of it is left in the places that ${PRODUCTNAME} uses in this account."
    ${Else}
      ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 100 $TextFont QUIET "The data that you did not tick is still there, and a new installation uses it again."
    ${EndIf}
  ${Else}
    !insertmacro StartPage "Uninstalled, with something left"
    ${Text} ${MARGIN} 144 ${CONTENT_WIDTH} 330 $TextFont QUIET "$Problems"
  ${EndIf}
  !insertmacro Buttons "" "Close"
  nsDialogs::Show
FunctionEnd

Function un.onUserAbort
  ${If} $IsDone = 1
    SetErrorLevel 0
  ${EndIf}
FunctionEnd
