# Put the game's bindings and settings back from a Dogleg safety copy.
#   .\Restore-Bindings.ps1                                        lists the copies
#   .\Restore-Bindings.ps1 -Copy 2026-12-23_013000                puts that copy back
#   .\Restore-Bindings.ps1 -Copy 2026-12-23_013000 -Only Bindings only the bindings and saved layouts
# Star Citizen must be closed. What the game folder holds now is set aside first, never deleted.
param([string]$Copy, [ValidateSet("All", "Bindings")][string]$Only = "All")
$ErrorActionPreference = "Stop"
$name = Split-Path -Leaf $PSScriptRoot
$root = Join-Path $env:USERPROFILE $(if ($name -eq "Dogleg") { "Dogleg backups" } else { "Dogleg backups ($name)" })
$config = Join-Path $PSScriptRoot "config.local.json"
if (-not (Test-Path -LiteralPath $config)) { throw "config.local.json was not found beside this script." }
$settings = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
if ($settings.backup.folder) { $root = $settings.backup.folder }
$from = Join-Path $root "game"
$manifest = $settings.manifest
if (-not [IO.Path]::IsPathRooted($manifest)) { $manifest = Join-Path $PSScriptRoot $manifest }
$live = Split-Path -Parent ([IO.Path]::GetFullPath($manifest))
$user = Join-Path $live "user\client\0"
$copies = @()
if (Test-Path -LiteralPath $from) {
    $copies = @(Get-ChildItem -LiteralPath $from -Directory |
        Where-Object { $_.Name -match '^\d{4}-\d{2}-\d{2}_\d{6}$' -and (Test-Path -LiteralPath (Join-Path $_.FullName "copy.json")) } |
        Sort-Object Name -Descending)
}
if (-not $copies) { throw "No safety copies in $from" }
if (-not $Copy) {
    Write-Host "Safety copies in $from"
    foreach ($c in $copies | Select-Object -First 40) {
        $about = Get-Content -LiteralPath (Join-Path $c.FullName "copy.json") -Raw | ConvertFrom-Json
        Write-Host ("  {0}  build {1}  {2}, {3} changes" -f $c.Name, $about.build, $about.why, $about.count)
    }
    Write-Host "To put one back, close Star Citizen and run: .\Restore-Bindings.ps1 -Copy $($copies[0].Name)"
    return
}
$source = $copies | Where-Object { $_.Name -eq $Copy }
if (-not $source) { throw "There is no copy named $Copy. Run this without -Copy to see them." }
if (Get-Process StarCitizen -ErrorAction SilentlyContinue) {
    throw "Star Citizen is running and would write over the restored files when it closes. Close it first."
}
if (-not (Test-Path -LiteralPath $live)) { throw "The game folder $live was not found." }
$about = Get-Content -LiteralPath (Join-Path $source.FullName "copy.json") -Raw | ConvertFrom-Json
# Only the files this copy lists, and only to the places Dogleg copies from.
$files = @($about.files | Where-Object {
        $_ -match '^(Profiles/default/(actionmaps|attributes|attributesVR)\.xml|Controls/Mappings/[^/\\:]+\.xml|customcharacters/[^/\\:]+\.chf|user\.cfg)$' })
if ($Only -eq "Bindings") {
    $files = @($files | Where-Object { $_ -eq "Profiles/default/actionmaps.xml" -or $_ -like "Controls/Mappings/*" })
}
if (-not $files) { throw "The copy $Copy holds nothing to put back." }
function Get-Target([string]$rel) {
    if ($rel -eq "user.cfg") { return Join-Path $live "user.cfg" }
    return Join-Path $user ($rel -replace '/', '\')
}
$aside = Join-Path $from ("before-restore-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
if (Test-Path -LiteralPath $aside) { throw "A restore ran a moment ago. Wait a second and run this again." }
# Set everything aside before the first file is replaced.
foreach ($rel in $files) {
    $now = Get-Target $rel
    if (Test-Path -LiteralPath $now) {
        $keep = Join-Path $aside ($rel -replace '/', '\')
        New-Item -ItemType Directory -Force (Split-Path -Parent $keep) | Out-Null
        Copy-Item -LiteralPath $now -Destination $keep
    }
}
foreach ($rel in $files) {
    $target = Get-Target $rel
    New-Item -ItemType Directory -Force (Split-Path -Parent $target) | Out-Null
    Copy-Item -LiteralPath (Join-Path $source.FullName ($rel -replace '/', '\')) -Destination $target -Force
}
Write-Host "Put back $($files.Count) files from $Copy (game build $($about.build))."
if (Test-Path -LiteralPath $aside) { Write-Host "The files from before are in $aside" }
