# Bring Dogleg's own records back from a daily backup.
#   .\Restore-Backup.ps1                  lists the days
#   .\Restore-Backup.ps1 -Day 2026-12-22  puts that day back
# The files in use now are set aside first, never deleted.
param([string]$Day)
$ErrorActionPreference = "Stop"
$local = Join-Path $PSScriptRoot ".local"
$name = Split-Path -Leaf $PSScriptRoot
$from = Join-Path $env:USERPROFILE $(if ($name -eq "Dogleg") { "Dogleg backups" } else { "Dogleg backups ($name)" })
$config = Join-Path $PSScriptRoot "config.local.json"
if (Test-Path -LiteralPath $config) {
    $chosen = (Get-Content -LiteralPath $config -Raw | ConvertFrom-Json).backup.folder
    if ($chosen) { $from = $chosen }
}
$days = @()
if (Test-Path -LiteralPath $from) {
    $days = @(Get-ChildItem -LiteralPath $from -Directory |
        Where-Object { $_.Name -match '^\d{4}-\d{2}-\d{2}$' } |
        Sort-Object Name -Descending)
}
if (-not $days) { throw "No backups in $from" }
if (-not $Day) {
    Write-Host "Backups in $from"
    foreach ($d in $days) {
        $files = @(Get-ChildItem -LiteralPath $d.FullName -File)
        Write-Host ("  {0}  {1} files" -f $d.Name, $files.Count)
    }
    Write-Host "To put a day back, close Dogleg and run: .\Restore-Backup.ps1 -Day $($days[0].Name)"
    return
}
$source = $days | Where-Object { $_.Name -eq $Day }
if (-not $source) { throw "There is no backup of $Day. Run this without -Day to see the days." }
$running = Get-Process dogleg -ErrorAction SilentlyContinue |
    Where-Object { -not $_.Path -or $_.Path.StartsWith($PSScriptRoot + "\", [StringComparison]::OrdinalIgnoreCase) }
if ($running) { throw "Dogleg is running and would write over the restored files. Close it first." }
# Only the live records a backup holds.
$files = @(Get-ChildItem -LiteralPath $source.FullName -File | Where-Object {
        $_.Name -match '^((earnings|jobs|hangar|preflight|incidents|goal)-live|gear)\.dpapi$|^(blueprints|inventory|materials|refinery|contracts|crafting|handins|links|load|fitted|outfit|pickups|tablet|overlay|range|exit|trips|fights)-live\.json$|^fps-live\.jsonl$|^(inventory-scan|bridge)\.json$|^(ship|pilot)-models\.txt$' })
if (-not $files) { throw "The backup of $Day is empty." }
New-Item -ItemType Directory -Force $local | Out-Null
$aside = Join-Path $local ("before-restore-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
New-Item -ItemType Directory $aside | Out-Null
# Set everything aside before the first file is replaced.
foreach ($f in $files) {
    $now = Join-Path $local $f.Name
    if (Test-Path -LiteralPath $now) { Copy-Item -LiteralPath $now -Destination $aside }
}
foreach ($f in $files) { Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $local $f.Name) -Force }
Write-Host "Put back $($files.Count) files from $Day. The ones from before are in $aside"
