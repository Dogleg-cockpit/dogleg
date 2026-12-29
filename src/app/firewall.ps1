# Windows Firewall, for the tray app and Setup. Windows asks about each program
# file once. When that question is missed or cancelled, it writes rules that
# block the program, and pages load forever on every other device.

# "open", or why other devices are kept out: "block", "none" or "all". Every
# user may read the rules. A rule counts when it names the program or the port:
# rules for store apps and services name neither.
function Get-DoglegWall([string]$Exe, [string]$Ip, [string]$Port) {
    $wall = New-Object -ComObject HNetCfg.FwPolicy2
    $private = 2
    if (!$wall.FirewallEnabled($private)) { 'open'; return }
    if ($wall.BlockAllInboundTraffic($private)) { 'all'; return }
    $allow = $false
    foreach ($r in $wall.Rules) {
        if (!$r.Enabled -or $r.Direction -ne 1 -or !($r.Profiles -band $private) -or $r.Protocol -notin 6, 256) { continue }
        $ports = "$($r.LocalPorts)"
        $named = @($ports -split ',' | ForEach-Object { $_.Trim() }) -contains $Port
        if ($r.ApplicationName) {
            if ([Environment]::ExpandEnvironmentVariables($r.ApplicationName) -ne $Exe) { continue }
            if ($ports -and $ports -ne '*' -and !$named) { continue }
        } elseif (!$named) { continue }
        $here = "$($r.LocalAddresses)"
        if ($here -and $here -ne '*' -and !(@($here -split ',') | Where-Object { ($_.Trim() -split '/')[0] -eq $Ip })) { continue }
        if ($r.Action -eq 0) { 'block'; return }
        $allow = $true
    }
    if ($allow -or $wall.DefaultInboundAction($private) -eq 1) { 'open' } else { 'none' }
}
# Needs an administrator. A block wins over every allow, so the blocks of this
# one program have to go.
function Open-DoglegWall([string]$Exe) {
    $ErrorActionPreference = 'Stop'
    Get-NetFirewallApplicationFilter | Where-Object { [Environment]::ExpandEnvironmentVariables($_.Program) -eq $Exe } | Get-NetFirewallRule |
        Where-Object { $_.Direction -eq 'Inbound' -and ($_.Action -eq 'Block' -or $_.DisplayName -eq 'Dogleg displays') } | Remove-NetFirewallRule
    $null = New-NetFirewallRule -DisplayName 'Dogleg displays' -Description 'Lets paired displays on the home network open Dogleg.' -Direction Inbound -Action Allow -Program $Exe -Protocol TCP -Profile Private
}
# The same through the question Windows asks for an administrator. The path
# goes between single quotes, where PowerShell takes curly ones for quotes too.
function Request-DoglegWall([string]$Exe) {
    $path = $Exe -replace "(['\u2018-\u201b])", '$1$1'
    $text = "function Open-DoglegWall {`n${function:Open-DoglegWall}`n}`nOpen-DoglegWall '$path'"
    $code = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($text))
    Start-Process powershell -Verb RunAs -Wait -WindowStyle Hidden -ArgumentList '-NoProfile', '-NonInteractive', '-EncodedCommand', $code
}
