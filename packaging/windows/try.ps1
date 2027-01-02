# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Try the Windows installer (D800): install the version before, start it, use
# it, update it, remove it, and look at what each step left.
#
#   pwsh packaging/windows/try.ps1 OLD-setup.exe NEW-setup.exe [-NoWindow]
#
# packages.yml runs it on a new machine. -NoWindow leaves out what needs a desktop.

param(
    [Parameter(Mandatory)][string]$Old,
    [Parameter(Mandatory)][string]$New,
    [switch]$NoWindow
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$app = Join-Path $env:LOCALAPPDATA 'Programs\Kyubi'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Kyubi.lnk'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Kyubi'
$appIdKey = 'HKCU:\Software\Classes\AppUserModelId\Kyubi'

function Fail([string]$what) { Write-Host "try: FAILED: $what"; exit 1 }
function Ok([string]$what) { Write-Host "try: ok: $what" }
function Expect([bool]$holds, [string]$what) { if (-not $holds) { Fail $what } }

# NSIS programs return at once from a console, so wait for the process. An
# uninstaller goes on in a copy of itself; `_?=` keeps it in place.
function Invoke-Setup([string]$file, [string[]]$arguments) {
    (Start-Process -FilePath $file -ArgumentList $arguments -Wait -PassThru).ExitCode
}

function Start-Kyubi([string]$what) {
    # Through the shortcut, as the Start menu does.
    Start-Process -FilePath $link
    foreach ($second in 1..90) {
        Start-Sleep 1
        $found = Get-Process kyubi -ErrorAction SilentlyContinue | Where-Object MainWindowHandle -NE 0
        if ($found) {
            Start-Sleep 3
            $found.Refresh()
            Expect (-not $found.HasExited) "$what ended by itself"
            Expect ($found.Path -eq (Join-Path $app 'kyubi.exe')) "$what is another program: $($found.Path)"
            Expect ($found.MainWindowTitle -like 'Kyubi*') "$what has the window '$($found.MainWindowTitle)'"
            Ok "$what shows its window, '$($found.MainWindowTitle)'"
            return $found
        }
    }
    Fail "$what showed no window"
}

# The lists that Windows keeps for the menus of icons, where one starts kyubi
# at the list of profiles (D1341).
function Get-IconMenu {
    $lists = Join-Path $env:APPDATA 'Microsoft\Windows\Recent\CustomDestinations'
    Get-ChildItem $lists -File -ErrorAction SilentlyContinue | Where-Object {
        [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($_.FullName)).Contains('--choose-profile') -or
        [Text.Encoding]::Unicode.GetString([IO.File]::ReadAllBytes($_.FullName), 1, $_.Length - 1).Contains('--choose-profile')
    }
}

function Stop-Kyubi {
    Get-Process kyubi, kyubi-decoder, kyubi-tor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 2
}

Expect (-not (Test-Path $app)) 'the machine is not clean'

Expect ((Invoke-Setup $Old '/S') -eq 0) 'the installer of the version before failed'
foreach ($file in 'kyubi.exe', 'kyubi-decoder.exe', 'kyubi-tor.exe', 'commit', 'LICENSE.txt', 'THIRD-PARTY.txt', 'uninstall.exe') {
    Expect (Test-Path (Join-Path $app $file)) "$file is not installed"
}
$line = Get-ItemProperty $uninstallKey
Expect ($line.DisplayName -eq 'Kyubi') 'the list of apps does not name kyubi'
$oldVersion = $line.DisplayVersion
Ok "installed, version $oldVersion"

$shortcut = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $link)).ParseName('Kyubi.lnk')
$appId = $shortcut.ExtendedProperty('System.AppUserModel.ID')
Expect ($appId -eq 'Kyubi') "the shortcut names the application '$appId'"
Expect ((New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq (Join-Path $app 'kyubi.exe')) `
    'the shortcut starts another program'
Ok 'the Start menu entry starts it and names the application'

# Windows PowerShell can call WinRT directly. The toast is made as kyubi's
# would be, under its name.
if (-not $NoWindow) {
    $toast = @'
$ErrorActionPreference = 'Stop'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml('<toast><visual><binding template="ToastGeneric"><text>Test</text></binding></visual></toast>')
$notifier = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Kyubi')
$notifier.Show((New-Object Windows.UI.Notifications.ToastNotification $xml))
Start-Sleep 2
"$($notifier.Setting) $([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('Kyubi').Count)"
[Windows.UI.Notifications.ToastNotificationManager]::History.Clear('Kyubi')
'@
    $answer = powershell -NoProfile -NonInteractive -Command $toast
    Expect ($answer -eq 'Enabled 1') "Windows did not take a notification: $answer"
    Expect (Test-Path (Get-ItemProperty $appIdKey).IconUri) 'the notification has no picture'
    Ok 'Windows shows notifications under its name'
}

# The Tor helper says where it listens before it needs a network.
$tor = New-Object Diagnostics.ProcessStartInfo (Join-Path $app 'kyubi-tor.exe')
$tor.Arguments = "--state-dir `"$env:TEMP\tor-s`" --cache-dir `"$env:TEMP\tor-c`" --port-hint 0"
$tor.UseShellExecute = $false
$tor.RedirectStandardInput = $true
$tor.RedirectStandardOutput = $true
$helper = [Diagnostics.Process]::Start($tor)
$first = $helper.StandardOutput.ReadLineAsync()
Expect ($first.Wait(30000)) 'the Tor helper says nothing'
Expect ($first.Result -like '*"type":"listening"*') "the Tor helper says '$($first.Result)'"
$helper.StandardInput.Close()
Expect ($helper.WaitForExit(15000)) 'the Tor helper does not end with its program'
Ok 'the Tor helper starts and ends'

# The decoder says what it can reach before it wants a file (D850). Started
# by hand it is only half confined, so what it says is not judged here.
$start = New-Object Diagnostics.ProcessStartInfo (Join-Path $app 'kyubi-decoder.exe')
$start.Arguments = "--parent $PID"
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$decoder = [Diagnostics.Process]::Start($start)
$decoder.StandardInput.Close()
Expect ($decoder.WaitForExit(15000)) 'the decoder does not end'
$hello = New-Object IO.MemoryStream
$decoder.StandardOutput.BaseStream.CopyTo($hello)
Expect ($hello.Length -eq 5) "the decoder said $($hello.Length) bytes and ended with $($decoder.ExitCode)"
Ok 'the decoder of received pictures starts and ends'

# The user's own files, in each place kyubi keeps them.
$kept = @{}
foreach ($file in 'kyubi\config\settings.jsonc', 'kyubi\data\of-the-user') {
    $path = Join-Path $env:APPDATA $file
    New-Item -ItemType Directory -Force (Split-Path $path) | Out-Null
    '{ "appearance.colours.mode": "dark" }' | Set-Content $path
}
if (-not $NoWindow) {
    Start-Kyubi 'the version before' | Out-Null

    # While it runs, nothing is replaced.
    $before = (Get-FileHash (Join-Path $app 'kyubi.exe')).Hash
    Expect ((Invoke-Setup $New '/S') -eq 2) 'the installer did not stop for a running kyubi'
    Expect ((Get-FileHash (Join-Path $app 'kyubi.exe')).Hash -eq $before) 'a running kyubi was replaced'
    Expect ((Get-ItemProperty $uninstallKey).DisplayVersion -eq $oldVersion) 'a refused update changed the version'
    Ok 'an update waits until kyubi is closed'
    Stop-Kyubi
}
# Kyubi moved the data out of the roaming folder at its start (D792).
$places = (Join-Path $env:APPDATA 'kyubi'), (Join-Path $env:LOCALAPPDATA 'kyubi\data')
foreach ($file in Get-ChildItem -Recurse -File ($places | Where-Object { Test-Path $_ })) {
    $kept[$file.FullName] = (Get-FileHash $file.FullName).Hash
}
Expect (@($kept.Keys -like '*\of-the-user').Count -eq 1) 'the user''s data is not where kyubi keeps it'
$oldCommit = Get-Content (Join-Path $app 'commit')
# What `just app-install` leaves beside the program.
New-Item -ItemType Directory (Join-Path $app 'previous') | Out-Null
'x' | Set-Content (Join-Path $app 'previous\kyubi.exe')

Expect ((Invoke-Setup $New '/S') -eq 0) 'the update failed'
Expect ((Get-Content (Join-Path $app 'commit')) -ne $oldCommit) 'the update left the version before'
Expect ((Get-ItemProperty $uninstallKey).DisplayVersion -ne $oldVersion) 'the list of apps names the old version'
foreach ($name in 'kyubi-new', 'previous') {
    Expect (-not (Test-Path (Join-Path $app $name))) "the update left $name behind"
}
foreach ($file in $kept.Keys) {
    Expect ((Get-FileHash $file).Hash -eq $kept[$file]) 'the update changed the user''s data'
}
Ok "updated to $((Get-ItemProperty $uninstallKey).DisplayVersion), and the user's data is as it was"
if (-not $NoWindow) {
    Start-Kyubi 'the new version' | Out-Null
    Expect (@(Get-IconMenu).Count -eq 1) 'the menu of the icon does not lead to the list of profiles'
    Ok 'the menu of the icon leads to the list of profiles'
    Stop-Kyubi
}

# What kyubi writes itself where its settings say that it opens links (D712):
# here all of it but `matrix:`, which another program has.
function Set-LinkClass($name, $command) {
    $key = New-Item -Force "HKCU:\Software\Classes\$name\shell\open\command"
    $key | Set-ItemProperty -Name '(default)' -Value $command
}
$starts = "`"$(Join-Path $app 'kyubi.exe')`" --open-link `"%1`""
$another = '"C:\Another program\kyubi.exe" "%1"'
Set-LinkClass 'Kyubi.Link' $starts
Set-LinkClass 'kyubi' $starts
Set-LinkClass 'matrix' $another
$capabilities = 'HKCU:\Software\Kyubi\Capabilities'
New-Item -Force "$capabilities\URLAssociations" |
    Set-ItemProperty -Name 'kyubi' -Value 'Kyubi.Link'
$programs = 'HKCU:\Software\RegisteredApplications'
if (-not (Test-Path $programs)) { New-Item $programs | Out-Null }
Set-ItemProperty $programs -Name 'Kyubi' -Value 'Software\Kyubi\Capabilities'

Expect ((Invoke-Setup (Join-Path $app 'uninstall.exe') '/S', "_?=$app") -eq 0) 'the removal failed'
foreach ($name in 'Kyubi.Link', 'kyubi') {
    Expect (-not (Test-Path "HKCU:\Software\Classes\$name")) "the removal left the link type $name"
}
Expect (@(Get-IconMenu).Count -eq 0) 'the removal left the menu of the icon'
Expect (-not (Test-Path $capabilities)) 'the removal left what kyubi says of its links'
Expect ('Kyubi' -notin (Get-Item $programs).Property) 'the removal left kyubi among the programs for links'
$opens = (Get-Item 'HKCU:\Software\Classes\matrix\shell\open\command').GetValue('')
Expect ($opens -eq $another) 'the removal took the links of another program'
Remove-Item -Recurse 'HKCU:\Software\Classes\matrix'
Ok 'the link types that start it are gone, and those of another program stay'
# In place it cannot delete itself; Windows' own list runs it without `_?=`.
$left = @(Get-ChildItem $app -ErrorAction SilentlyContinue | Where-Object Name -NE 'uninstall.exe')
Expect ($left.Count -eq 0) "the removal left $(($left | ForEach-Object Name) -join ', ')"
foreach ($path in $link, $uninstallKey, $appIdKey) {
    Expect (-not (Test-Path $path)) "the removal left $path"
}
foreach ($file in $kept.Keys) {
    Expect (Test-Path $file) 'the removal took the user''s data'
}
Remove-Item -Recurse $app
Ok 'removed; the user''s data stays'

# As the list of apps removes it.
Expect ((Invoke-Setup $New '/S') -eq 0) 'installing again failed'
$command = (Get-ItemProperty $uninstallKey).QuietUninstallString
cmd /c $command
foreach ($second in 1..30) {
    if (-not (Test-Path $app)) { break }
    Start-Sleep 1
}
Expect (-not (Test-Path $app)) 'the removal from the list of apps left files'
Ok 'installed again and removed from the list of apps'
Write-Host "try: passed on $((Get-CimInstance Win32_OperatingSystem).Caption)"
exit 0
