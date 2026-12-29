Set-Location $PSScriptRoot
$Host.UI.RawUI.WindowTitle = 'Dogleg - LIVE telemetry check'
Write-Host 'Dogleg | LIVE check | Paired control devices can send commands' -ForegroundColor Cyan
Write-Host 'Diagnostics store connection state, field availability, seat changes and action catalog. Recorder remembers automatic ship capture. Change it in Recorder. Hangar remembers piloted models by default. Disable detection in Hangar.'
Write-Host 'Open the address printed below and use the CONTROL code for buttons or display code for viewing.'
$env:DOGLEG_CHECK='1'
New-Item -ItemType Directory -Path .local -Force | Out-Null
try { & ./Start.ps1 -Live -Console } finally { Remove-Item Env:DOGLEG_CHECK }
