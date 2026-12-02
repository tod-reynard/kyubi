# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Q90 (docs/open-questions.md): on a GitHub Windows runner, can a job change
# the audit policy and the firewall, and do Filtering Platform events 5156
# (connection allowed) and 5157 (connection blocked) record loopback
# connections? The OS-level leak tier (docs/testing-and-automation.md, 11)
# depends on the answers. Every step reports what happened and goes on, and
# the last lines are a summary to copy into open-questions.md. It changes
# only the runner, which is discarded after the job.

$ErrorActionPreference = 'Continue'
$results = [ordered]@{}

function Say($text) { Write-Output "q90: $text" }

# 0. Are we elevated?
$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$results.elevated = $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Say "elevated=$($results.elevated)"

# 1. Turn on auditing of Filtering Platform connections.
$set = auditpol /set /subcategory:"Filtering Platform Connection" /success:enable /failure:enable 2>&1
$results.auditpol_set_exit = $LASTEXITCODE
Say "auditpol /set exit=$LASTEXITCODE output=$($set -join ' ')"
$get = auditpol /get /subcategory:"Filtering Platform Connection" 2>&1
Say "auditpol /get: $($get -join ' | ')"

function Connect-Loopback([int] $port) {
    # A connection attempt to 127.0.0.1:$port; returns whether it connected.
    $client = [System.Net.Sockets.TcpClient]::new()
    try {
        $task = $client.ConnectAsync('127.0.0.1', $port)
        return $task.Wait(3000) -and $client.Connected
    } catch {
        return $false
    } finally {
        $client.Dispose()
    }
}

function Start-Listener {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    return $listener
}

function Count-Events([int] $id, [datetime] $since, [int] $port) {
    # Filtering Platform events whose text names the port.
    $events = Get-WinEvent -FilterHashtable @{ LogName = 'Security'; Id = $id; StartTime = $since } -ErrorAction SilentlyContinue
    $matching = @($events | Where-Object { $_.Message -match "\b$port\b" })
    return $matching
}

# 2. A loopback connection with auditing on, then the 5156 events for it.
$since = (Get-Date).AddSeconds(-2)
$listener = Start-Listener
$port = $listener.LocalEndpoint.Port
$connected = Connect-Loopback $port
Start-Sleep -Seconds 3
$listener.Stop()
$allowed = Count-Events 5156 $since $port
$results.loopback_connected = $connected
$results.events_5156_for_loopback = $allowed.Count
Say "loopback connect to port $port connected=$connected; 5156 events naming the port: $($allowed.Count)"
if ($allowed.Count -gt 0) {
    Say "first 5156 event:"
    $allowed[0].Message -split "`n" | Select-Object -First 25 | ForEach-Object { Say "  $_" }
}

# 3. A firewall rule that blocks outbound TCP to one loopback port.
$since = (Get-Date).AddSeconds(-2)
$listener = Start-Listener
$blockedPort = $listener.LocalEndpoint.Port
$rule = $null
try {
    $rule = New-NetFirewallRule -DisplayName 'q90-probe-block' -Direction Outbound -Action Block `
        -Protocol TCP -RemoteAddress 127.0.0.1 -RemotePort $blockedPort -ErrorAction Stop
    $results.firewall_rule_added = $true
} catch {
    $results.firewall_rule_added = $false
    Say "firewall rule not added: $($_.Exception.Message)"
}
$connectedThroughRule = Connect-Loopback $blockedPort
Start-Sleep -Seconds 3
$listener.Stop()
$results.blocked_rule_stopped_loopback = -not $connectedThroughRule
$blocked = Count-Events 5157 $since $blockedPort
$results.events_5157_for_loopback = $blocked.Count
Say "with the block rule, connect to port $blockedPort connected=$connectedThroughRule; 5157 events naming the port: $($blocked.Count)"
if ($blocked.Count -gt 0) {
    Say "first 5157 event:"
    $blocked[0].Message -split "`n" | Select-Object -First 25 | ForEach-Object { Say "  $_" }
}
if ($rule) {
    Remove-NetFirewallRule -DisplayName 'q90-probe-block' -ErrorAction SilentlyContinue
    $results.firewall_rule_removed = -not (Get-NetFirewallRule -DisplayName 'q90-probe-block' -ErrorAction SilentlyContinue)
}

# 4. The firewall profiles, for the record.
Get-NetFirewallProfile | ForEach-Object { Say "firewall profile $($_.Name): enabled=$($_.Enabled) outbound=$($_.DefaultOutboundAction)" }

Say "summary:"
foreach ($key in $results.Keys) { Say "  $key=$($results[$key])" }
