# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The network-leak harness's OS-level tier on Windows
# (docs/testing-and-automation.md, 11). `leak.sh --os` starts it from an
# elevated shell; CI's leak-os-windows job runs it. It changes machine-wide
# policy while it runs (Q90), so run it only in CI or with the owner's
# go-ahead; it restores the audit policy and removes its rule afterwards.
#
# It turns on Filtering Platform connection auditing (events 5156 and 5157)
# and adds an outbound block rule for the probe binary, which covers every
# non-loopback address (Windows Firewall does not filter loopback). Then:
#
# 1. the leak tier (leak.sh) with KYUBI_LEAK_OS=1: after each probe exits,
#    leak.rs reads its process's events and requires every outbound
#    connection to go to the one loopback address the run allows;
# 2. the external canary (leak.sh --canaries): a probe connection to
#    TEST-NET-1, which the block rule stops and whose event the verdict
#    must FAIL. It runs only when every firewall profile is on, so the
#    rule holds. The DNS canary is Linux-only: on Windows the DNS Client
#    service makes the query, so the tripwire resolver is the DNS check.
#
# Prints `RAN tier=leak-os tests=N` or `FAILED tier=leak-os reason=...`.

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = (Resolve-Path (Join-Path $here '..\..')).Path
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$out = Join-Path $target 'leak\os'
$probe = Join-Path $target 'debug\kyubi-leak-probe.exe'
# "Filtering Platform Connection", by GUID so the system language does not matter.
$subcategory = '{0CCE9226-69AE-11D9-BED3-505054503030}'
$rule = 'kyubi-leak-block'

function Fail([string]$reason, [string]$why) {
    Write-Host "leak-os: $why"
    Write-Host "FAILED tier=leak-os reason=$reason"
    exit 1
}

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $admin) {
    Write-Host 'SKIPPED tier=leak-os reason=not-elevated'
    exit 0
}

if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null

Push-Location $root
try {
    & cargo nextest run --locked --workspace --no-run *> (Join-Path $out 'build.log')
    if ($LASTEXITCODE -ne 0) { Fail 'build' 'the tests did not build' }
    if (-not (Test-Path $probe)) { Fail 'build' 'the probe binary is missing' }

    $backup = Join-Path $out 'audit-before.txt'
    & auditpol /get /subcategory:$subcategory /r | Out-File -Encoding utf8 $backup
    $before = (Get-Content $backup | Where-Object { $_ -ne '' } | ConvertFrom-Csv)[0].'Inclusion Setting'
    $ok = $true
    $reasons = @()
    $tests = 0
    try {
        & auditpol /set /subcategory:$subcategory /success:enable /failure:enable | Out-Null
        if ($LASTEXITCODE -ne 0) { Fail 'audit' 'auditpol could not turn on connection auditing' }
        New-NetFirewallRule -DisplayName $rule -Direction Outbound -Program $probe `
            -RemoteAddress Any -Action Block | Out-Null

        $env:KYUBI_LEAK_OS = '1'
        $env:KYUBI_LEAK_OS_DIR = Join-Path $out 'sensor'
        $clean = Join-Path $out 'clean.txt'
        & sh (Join-Path $here 'leak.sh') *> $clean
        if ($LASTEXITCODE -ne 0) { $ok = $false; $reasons += 'leak-tier' }
        Get-Content $clean
        $tests += @(Select-String -Path $clean -Pattern '^LEAK ').Count

        $profiles = Get-NetFirewallProfile
        if (@($profiles | Where-Object { -not $_.Enabled }).Count -eq 0) {
            $canaries = Join-Path $out 'canaries.txt'
            & sh (Join-Path $here 'leak.sh') --canaries *> $canaries
            if ($LASTEXITCODE -ne 0) { $ok = $false; $reasons += 'canary-verdict' }
            Get-Content $canaries
            $tests += @(Select-String -Path $canaries -Pattern '^LEAK ').Count
        } else {
            $ok = $false
            $reasons += 'firewall-off'
            Write-Host 'leak-os: a firewall profile is off, so the canary would leave the machine; not run'
        }
    } finally {
        Remove-NetFirewallRule -DisplayName $rule -ErrorAction SilentlyContinue
        # Put the subcategory back as it was.
        $success = if ($before -match 'Success') { 'enable' } else { 'disable' }
        $failure = if ($before -match 'Failure') { 'enable' } else { 'disable' }
        & auditpol /set /subcategory:$subcategory /success:$success /failure:$failure | Out-Null
        Remove-Item Env:KYUBI_LEAK_OS, Env:KYUBI_LEAK_OS_DIR -ErrorAction SilentlyContinue
    }
} finally {
    Pop-Location
}

if ($ok) {
    Write-Host "RAN tier=leak-os tests=$tests"
    exit 0
}
Write-Host "FAILED tier=leak-os reason=$($reasons -join ',')"
exit 1
