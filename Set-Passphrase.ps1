param([switch]$Forget)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\scripts\credential.ps1"
$path=Join-Path $PSScriptRoot '.local\telemetry.dpapi'
if ($Forget) {
    if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path }
    Write-Host 'Saved Dogleg passphrase removed. Restart to clear active sessions.'
    return
}
$Host.UI.RawUI.WindowTitle='Dogleg - Save telemetry passphrase'
New-Item -ItemType Directory -Force (Join-Path $PSScriptRoot '.local')|Out-Null
Write-Host 'One-time setup for this Windows account. Use the game telemetry passphrase, not the display pairing code.' -ForegroundColor Cyan
$secret=Read-Host 'Paste the game telemetry passphrase and press Enter' -AsSecureString
try { Save-DoglegPassphrase $secret $path }
finally { $secret.Dispose() }
Write-Host 'Saved using Windows DPAPI. You can close this window.' -ForegroundColor Green
