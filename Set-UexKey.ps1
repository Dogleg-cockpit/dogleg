# An optional UEX access token for downloading market prices. Typed hidden, kept
# encrypted for this Windows account in .local, and never shown, logged or sent
# to a display. Not the secret key of a UEX account: that one opens the account.
#   .\Set-UexKey.ps1          saves or replaces the key
#   .\Set-UexKey.ps1 -Forget  removes it
param([switch]$Forget)
$ErrorActionPreference='Stop'
. "$PSScriptRoot\scripts\credential.ps1"
$path=Join-Path $PSScriptRoot '.local\uex.dpapi'
if ($Forget) {
    if (Test-Path -LiteralPath $path) {
        Remove-Item -LiteralPath $path
        Write-Host 'UEX key removed from this PC. To make it useless everywhere, also delete it on the UEX site.' -ForegroundColor Green
    } else { Write-Host 'No UEX key is saved.' }
    return
}
New-Item -ItemType Directory -Force (Join-Path $PSScriptRoot '.local')|Out-Null
Write-Host 'Prices work without a key, so this is optional.'
Write-Host 'Use the access token of an app from the My Apps page at uexcorp.space, not the secret key of your UEX account.' -ForegroundColor Yellow
Write-Host 'Paste it here. It stays hidden and is encrypted for this Windows account.' -ForegroundColor Cyan
$secret=Read-Host 'UEX access token, then press Enter' -AsSecureString
try {
    if (!$secret.Length) { Write-Host 'Nothing was typed, so nothing was changed.' -ForegroundColor Yellow; return }
    Save-DoglegPassphrase $secret $path
} finally { $secret.Dispose() }
Write-Host 'Saved. Dogleg needs no restart to use it. You can close this window.' -ForegroundColor Green
