# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Exclude the workspace, Cargo/rustup homes, and runner temp directory from
# Windows Defender real-time scanning so compiling, linking, cache extraction,
# and cargo-nextest process launches are not scanned per file.
#
# This only makes a job faster. On some runners Defender's service does not run
# and Add-MpPreference fails (0x800106ba), which is no reason to fail the build.
$ErrorActionPreference = "Stop"

$paths = @(
    $env:GITHUB_WORKSPACE,
    $env:CARGO_HOME,
    $env:RUSTUP_HOME,
    $env:RUNNER_TEMP,
    "$env:USERPROFILE\.cargo",
    "$env:USERPROFILE\.rustup"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -Unique

if ($paths) {
    try {
        Add-MpPreference -ExclusionPath $paths
    } catch {
        Write-Output "::warning::Defender took no exclusions, so this job is slower: $_"
    }
}
exit 0
