<#
.SYNOPSIS
Installs, starts, updates and uninstalls Rawbyte on a fresh Windows runner, and checks what is left.

.DESCRIPTION
It adds a certificate authority to the trust store, saves passwords and deletes folders of the
account. So it refuses to run anywhere except on a hosted GitHub Actions runner.

Build both installers with the engine, and give the second one a higher version. `bundle` passes
its options on to `tauri build`, where `--bundles nsis --config <file>` sets the version.

.PARAMETER Old
The installer with the lower version.

.PARAMETER New
The installer with the higher version.
#>
param(
  [Parameter(Mandatory)] [string] $Old,
  [Parameter(Mandatory)] [string] $New
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  [Console]::Error.WriteLine('this script only runs on a hosted GitHub Actions runner')
  exit 1
}

$Old = (Resolve-Path $Old).Path
$New = (Resolve-Path $New).Path
$program = "$env:LOCALAPPDATA\Programs\Rawbyte"
$uninstaller = "$program\uninstall.exe"
$local = "$env:LOCALAPPDATA\io.github.bankkroll.rawbyte"
$roaming = "$env:APPDATA\io.github.bankkroll.rawbyte"
$projects = "$env:USERPROFILE\Rawbyte"
$outside = "$env:RUNNER_TEMP\rawbyte-outside"
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rawbyte'
$proxy = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'

# -----------------------------------------------------------------------------
# Helpers
# -----------------------------------------------------------------------------

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class Desktop {
  delegate bool Visit(IntPtr window, IntPtr extra);
  [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr extra);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Visit visit, IntPtr extra);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr window);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int length);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr first, StringBuilder second, uint flags, uint limit, out IntPtr result);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr window, uint message, IntPtr first, IntPtr second, uint flags, uint limit, out IntPtr result);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);

  static string TextOf(IntPtr window) {
    var text = new StringBuilder(1024);
    IntPtr length;
    SendMessageTimeoutW(window, 0x000D, (IntPtr)text.Capacity, text, 2, 1000, out length);
    return text.ToString().Replace("&", "");
  }

  static string ClassOf(IntPtr window) {
    var text = new StringBuilder(64);
    GetClassNameW(window, text, text.Capacity);
    return text.ToString();
  }

  static List<IntPtr> Dialogs() {
    var found = new List<IntPtr>();
    EnumWindows((window, extra) => {
      if (IsWindowVisible(window) && IsWindowEnabled(window) && ClassOf(window) == "#32770") found.Add(window);
      return true;
    }, IntPtr.Zero);
    return found;
  }

  // The first visible button whose text starts with `text`, in any dialog that takes input.
  public static IntPtr Button(string text) {
    var button = IntPtr.Zero;
    foreach (var dialog in Dialogs()) {
      EnumChildWindows(dialog, (window, extra) => {
        if (!IsWindowVisible(window) || ClassOf(window) != "Button") return true;
        if (!TextOf(window).StartsWith(text, StringComparison.OrdinalIgnoreCase)) return true;
        button = window;
        SetForegroundWindow(dialog);
        return false;
      }, IntPtr.Zero);
      if (button != IntPtr.Zero) break;
    }
    return button;
  }

  // Posted, because a click that opens a question returns only after the answer.
  public static void Click(IntPtr button) { PostMessageW(button, 0x00F5, IntPtr.Zero, IntPtr.Zero); }

  public static bool IsTicked(IntPtr button) {
    IntPtr state;
    SendMessageTimeoutW(button, 0x00F0, IntPtr.Zero, IntPtr.Zero, 2, 1000, out state);
    return state == (IntPtr)1;
  }

  public static string Describe() {
    var all = new StringBuilder();
    foreach (var dialog in Dialogs()) {
      all.AppendLine("window: " + TextOf(dialog));
      EnumChildWindows(dialog, (window, extra) => {
        if (IsWindowVisible(window)) all.AppendLine("  " + ClassOf(window) + ": " + TextOf(window));
        return true;
      }, IntPtr.Zero);
    }
    return all.ToString();
  }
}
'@

$script:failures = 0
function Check([string] $What, [bool] $IsRight) {
  if ($IsRight) { Write-Output "ok    $What"; return }
  $script:failures += 1
  Write-Output "FAIL  $What"
}

function Wait-Until([string] $What, [scriptblock] $Test, [int] $Seconds = 60) {
  $end = (Get-Date).AddSeconds($Seconds)
  while ((Get-Date) -lt $end) {
    if (& $Test) { return }
    Start-Sleep -Milliseconds 300
  }
  throw "waited in vain for: $What`n$([Desktop]::Describe())"
}

function Invoke-Program([string] $File, [string[]] $Arguments) {
  $process = Start-Process $File $Arguments -PassThru
  # Without reading this now, the exit code is not available later.
  $null = $process.Handle
  if (-not $process.WaitForExit(180000)) {
    throw "$File does not end`n$([Desktop]::Describe())"
  }
  $process.ExitCode
}

function Select-Button([string] $Text) {
  Wait-Until "the button $Text" { [Desktop]::Button($Text) -ne [IntPtr]::Zero }
  Start-Sleep -Milliseconds 500
  $button = [Desktop]::Button($Text)
  [Desktop]::Click($button)
  # Two questions in a row have the same button, so the first one has to go away.
  Wait-Until "an answer to $Text" { [Desktop]::Button($Text) -ne $button }
}

function Add-Tick([string] $Text) {
  Wait-Until "the box $Text" { [Desktop]::Button($Text) -ne [IntPtr]::Zero }
  Check "nothing is ticked before: $Text" (-not [Desktop]::IsTicked([Desktop]::Button($Text)))
  [Desktop]::Click([Desktop]::Button($Text))
  Wait-Until "a tick at $Text" { [Desktop]::IsTicked([Desktop]::Button($Text)) } 10
}

function Get-Version {
  if (Test-Path $entry) { (Get-ItemProperty $entry).DisplayVersion } else { '' }
}

function Get-Authorities {
  Get-ChildItem Cert:\CurrentUser\Root | Where-Object Subject -Like '*Rawbyte Local Authority*'
}

function Get-Roots {
  (Get-ChildItem Cert:\CurrentUser\Root, Cert:\LocalMachine\Root).Thumbprint -join ','
}

function Test-Password([string] $Name) {
  [bool] (cmdkey /list | Select-String -SimpleMatch "target=$Name")
}

function Get-ProxySettings {
  Get-ItemProperty $proxy | Select-Object ProxyEnable, ProxyServer, AutoConfigURL | ConvertTo-Json
}

# The uninstaller goes on as a copy of itself, so the end of the first process says nothing.
function Wait-Uninstalled {
  Wait-Until 'the end of the uninstaller' {
    -not (Test-Path $program) -and -not (Test-Path $entry)
  }
}

# -----------------------------------------------------------------------------
# Install, start, update and the refused downgrade
# -----------------------------------------------------------------------------

$rootsBefore = Get-Roots
$proxyBefore = Get-ProxySettings

Check 'a silent installation ends with 0' ((Invoke-Program $Old '/S') -eq 0)
foreach ($file in 'rawbyte-desktop.exe', 'rawbyte-engine.exe', 'rawbyte-sandbox-helper.exe',
  'rawbyte-import-worker.exe', 'uninstall.exe') {
  Check "$file is installed" (Test-Path "$program\$file")
}
$oldVersion = Get-Version
Check 'Windows lists it' ($oldVersion -ne '')
Check 'it is in the start menu' (
  Test-Path "$([Environment]::GetFolderPath('Programs'))\Rawbyte.lnk"
)
Check 'it is not on the desktop' (
  -not (Test-Path "$([Environment]::GetFolderPath('Desktop'))\Rawbyte.lnk")
)

$app = Start-Process "$program\rawbyte-desktop.exe" -PassThru
$null = $app.Handle
Wait-Until 'the window of the app' { $app.Refresh(); $app.MainWindowHandle -ne 0 }
Wait-Until 'the engine' { Get-Process rawbyte-engine -ErrorAction SilentlyContinue }
Start-Sleep -Seconds 10
Check 'the app still runs after ten seconds' (-not $app.HasExited)
Check 'the engine runs from the program folder' (
  @(Get-Process rawbyte-engine)[0].Path -eq "$program\rawbyte-engine.exe"
)

Check 'a silent update refuses while the app runs' ((Invoke-Program $New '/S') -eq 1)
Check 'and changes nothing' ((Get-Version) -eq $oldVersion -and -not $app.HasExited)

$null = $app.CloseMainWindow()
Wait-Until 'the end of the app' { $app.HasExited }
Wait-Until 'the end of the engine' {
  -not (Get-Process rawbyte-engine -ErrorAction SilentlyContinue)
} 90

Check 'an update ends with 0' ((Invoke-Program $New '/S') -eq 0)
$newVersion = Get-Version
Check 'and changes the version' ($newVersion -ne $oldVersion)
Check 'the older version is refused' ((Invoke-Program $Old '/S') -eq 1)
Check 'also with the switch of the updater' ((Invoke-Program $Old '/S', '/UPDATE') -eq 1)
Check 'and nothing changed' ((Get-Version) -eq $newVersion)
Check 'the trusted certificates are as before' ($rootsBefore -eq (Get-Roots))
Check 'the proxy settings are as before' ($proxyBefore -eq (Get-ProxySettings))

# -----------------------------------------------------------------------------
# A silent uninstallation keeps all data
# -----------------------------------------------------------------------------

New-Item -ItemType Directory -Force $outside, "$projects\one\sub", "$projects\own", $roaming,
  "$local\engine\authority" | Out-Null
Set-Content "$outside\keep.txt" 'keep'
Set-Content "$projects\one\rawbyte.json" '{}'
Set-Content "$projects\one\sub\traffic" 'x'
Set-Content "$projects\own\note.txt" 'not a project'
Set-Content "$local\engine\settings.db" 'x'
Set-Content "$local\engine\authority\certificate.pem" 'x'
Set-Content "$roaming\appearance.json" '{}'
Set-ItemProperty "$projects\one\sub\traffic" IsReadOnly $true
New-Item -ItemType Junction "$projects\one\link" -Target $outside | Out-Null
New-Item -ItemType Junction "$local\link" -Target $outside | Out-Null
foreach ($name in 'RawbyteOther/x', 'Other/y', 'Rawbyte/authority-key', 'Rawbyte/api-key') {
  $null = cmdkey "/generic:$name" /user:test /pass:test
}
Check 'the passwords for the test exist' (
  (Test-Password 'Rawbyte/api-key') -and (Test-Password 'Other/y')
)

$certificate = New-SelfSignedCertificate -Subject 'CN=Rawbyte Local Authority test' `
  -CertStoreLocation Cert:\CurrentUser\My -Type Custom -KeyUsage CertSign
$null = Export-Certificate $certificate -FilePath "$env:RUNNER_TEMP\authority.cer"
Remove-Item $certificate.PSPath
# Windows asks about a new authority, so another process adds it while this one answers.
$adding = Start-Process certutil '-user', '-addstore', 'Root', "$env:RUNNER_TEMP\authority.cer" -PassThru
Select-Button 'Yes'
Wait-Until 'the new authority' { $adding.HasExited -and @(Get-Authorities).Count -eq 1 }

$null = Start-Process $uninstaller '/S'
Wait-Uninstalled
Check 'it keeps projects' (Test-Path "$projects\one\sub\traffic")
Check 'it keeps settings' (Test-Path "$local\engine\settings.db")
Check 'it keeps passwords' (Test-Password 'Rawbyte/api-key')
Check 'it keeps the certificate' (@(Get-Authorities).Count -eq 1)

# -----------------------------------------------------------------------------
# Uninstalling with everything ticked
# -----------------------------------------------------------------------------

Check 'it can be installed again' ((Invoke-Program $New '/S') -eq 0)
$null = Start-Process $uninstaller
foreach ($name in 'Settings', 'Passwords and keys', 'Certificate for', 'Projects (1)') {
  Add-Tick $name
}
Select-Button 'Uninstall'
# The first question is about the projects. Windows asks the second one, about the certificate.
Select-Button 'Yes'
Select-Button 'Yes'
Select-Button 'Close'
Wait-Uninstalled
Check 'the project is gone' (-not (Test-Path "$projects\one"))
Check 'a folder that is no project stays' (Test-Path "$projects\own\note.txt")
Check 'the settings are gone' (-not (Test-Path $local) -and -not (Test-Path $roaming))
Check 'the certificate is gone' (@(Get-Authorities).Count -eq 0)
Check 'its key is gone' (-not (Test-Password 'Rawbyte/authority-key'))
Check 'the passwords are gone' (-not (Test-Password 'Rawbyte/api-key'))
Check 'passwords of other programs stay' (
  (Test-Password 'RawbyteOther/x') -and (Test-Password 'Other/y')
)
Check 'nothing behind a junction was touched' ((Get-Content "$outside\keep.txt") -eq 'keep')

# -----------------------------------------------------------------------------
# A projects folder that is a junction is left alone
# -----------------------------------------------------------------------------

Remove-Item -Recurse -Force $projects
New-Item -ItemType Directory "$outside\two" | Out-Null
Set-Content "$outside\two\rawbyte.json" '{}'
New-Item -ItemType Junction $projects -Target $outside | Out-Null
Check 'it can be installed a third time' ((Invoke-Program $New '/S') -eq 0)
$null = Start-Process $uninstaller
Wait-Until 'the uninstaller' { [Desktop]::Button('Uninstall') -ne [IntPtr]::Zero }
Check 'a linked projects folder is not offered' ([Desktop]::Button('Projects') -eq [IntPtr]::Zero)
Select-Button 'Uninstall'
Select-Button 'Close'
Wait-Uninstalled
Check 'and its projects stay' (Test-Path "$outside\two\rawbyte.json")

if ($script:failures -gt 0) {
  Write-Output "$($script:failures) checks failed"
  exit 1
}
Write-Output 'every check passed'
