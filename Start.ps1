param([switch]$Live,[switch]$Build,[switch]$Console)
# PowerShell drops an option it does not know, such as --live, without a word.
foreach ($word in $args) {
    if ($word -match '^-{0,2}live$') { $Live=$true }
    elseif ($word -match '^-{0,2}build$') { $Build=$true }
    elseif ($word -match '^-{0,2}console$') { $Console=$true }
    else { throw "Unknown option '$word'. Use .\Start.ps1 -Live for the real game or .\Start.ps1 for the simulator." }
}
# The tray app runs the real game's display without a window and updates it.
$app = Join-Path $PSScriptRoot 'Dogleg.exe'
$running = Get-Process Dogleg -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }
if ($Live -and !$Build -and !$Console -and (Test-Path -LiteralPath $app)) {
    Start-Process -FilePath $app -WorkingDirectory $PSScriptRoot
    Write-Host 'Dogleg runs in the system tray, beside the clock. Use -Console for a window instead.'
    return
}
if ($running) { throw 'Dogleg runs in the system tray. Choose Quit there first.' }
. "$PSScriptRoot\scripts\env.ps1"
if ($Build -or !(Test-Path .local/dogleg.exe) -or !(Test-Path dist/index.html)) { & ./scripts/build.ps1 }
trap {
    $failure = "Startup failed on line $($_.InvocationInfo.ScriptLineNumber) [$($_.Exception.GetType().Name)] $($_.FullyQualifiedErrorId)"
    Set-Content .local/startup-error.txt $failure
    throw
}
$binary = Join-Path $PWD '.local\dogleg.exe'
if (Test-Path config.local.json) {
    $cfg=Get-Content config.local.json -Raw | ConvertFrom-Json
    if ($cfg.bind -ne '127.0.0.1') {
        $address=Get-NetIPAddress -AddressFamily IPv4 -IPAddress $cfg.bind -ErrorAction Stop
        $network=Get-NetConnectionProfile -InterfaceIndex $address.InterfaceIndex
        if ($network.NetworkCategory -ne 'Private') { throw 'Dogleg requires a private network profile for LAN use.' }
        # Use an existing, already approved development build only when byte-identical.
        $verified=Join-Path $PWD '.tools\verified\debug\dogleg.exe'
        function Get-DoglegBinaryDigest([string]$Path) {
            $hash=[Security.Cryptography.SHA256]::Create()
            $stream=[IO.File]::OpenRead($Path)
            try { [Convert]::ToBase64String($hash.ComputeHash($stream)) }
            finally { $stream.Dispose(); $hash.Dispose() }
        }
        # A staged LAN release can wait for an active flight to finish.
        $pending=Join-Path $PWD '.local\pending-lan.sha256'
        if ((Test-Path -LiteralPath $pending) -and (Test-Path -LiteralPath $verified)) {
            $expected=(Get-Content -LiteralPath $pending -Raw).Trim()
            if ($expected -ceq (Get-DoglegBinaryDigest $binary)) {
                if (Get-Process -Name dogleg -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $verified }) {
                    throw 'Dogleg is already running. Stop the existing server after recording ends.'
                }
                # Windows and the virus scanner hold a program file for a moment
                # after it stopped, so the copy is tried for half a minute.
                for ($try=0; $try -lt 60; $try++) {
                    try { Copy-Item -LiteralPath $binary -Destination $verified -Force; break }
                    catch [IO.IOException] { if ($try -eq 59) { throw }; Start-Sleep -Milliseconds 500 }
                }
                if ((Get-DoglegBinaryDigest $verified) -cne $expected) { throw 'Staged LAN build verification failed.' }
                Remove-Item -LiteralPath $pending
            }
        }
        if ((Test-Path $verified) -and ((Get-DoglegBinaryDigest $binary) -eq (Get-DoglegBinaryDigest $verified))) { $binary=$verified }
        try { $Host.UI.RawUI.WindowTitle='Dogleg - HTTPS LIVE display' } catch { Write-Host 'Dogleg LAN' }
        Write-Host "Private LAN https://$($cfg.bind):$($cfg.port) - verify the fingerprint on each display." -ForegroundColor Cyan
    }
}
if ($Live) {
    $other = Get-Process Dogleg -ErrorAction SilentlyContinue | Where-Object { $_.Path -and !$_.Path.StartsWith("$PSScriptRoot\", 'OrdinalIgnoreCase') } | Select-Object -First 1
    if ($other) { Write-Host "Another Dogleg is running: $($other.Path). Quit it first, so that only one follows the game." -ForegroundColor Yellow }
    Write-Host 'LIVE. Use only after accepting CIG terms. CONTROL grants gameplay input. Display is view-only. Remembered devices keep their role.'
    . "$PSScriptRoot\scripts\credential.ps1"
    Start-DoglegLive $binary (Join-Path $PSScriptRoot '.local\telemetry.dpapi')
    return
} else {
    Write-Host 'SIMULATOR, not the real game. Paired devices will ask for a code here. For the real game run .\Start.ps1 -Live' -ForegroundColor Yellow
    & $binary --mock
}
if ($LASTEXITCODE) { throw 'Dogleg stopped with an error. Check the message above.' }
