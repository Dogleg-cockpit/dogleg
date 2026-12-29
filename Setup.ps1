# Sets Dogleg up for wherever Star Citizen is installed. Safe to run again:
# it keeps your records and your other settings in config.local.json.
#
#   .\Setup.ps1                                   asks for everything
#   .\Setup.ps1 -Game 'E:\RSI\StarCitizen'        names the game folder
#   .\Setup.ps1 -Game ... -Address 127.0.0.1 -Port 4183 -NoPassphrase   asks nothing
param([string]$Game, [string]$Address, [int]$Port, [switch]$NoPassphrase)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$local = Join-Path $here '.local'
$file = Join-Path $here 'config.local.json'
$slash = [IO.Path]::DirectorySeparatorChar

# The LIVE folder in what was typed or found: LIVE itself or a folder above it.
function Find-Live([string]$Path) {
    if (!$Path) { return }
    $path = $Path.Trim().Trim('"').TrimEnd('\', '/')
    if (!$path) { return }
    if ($path -match '^[A-Za-z]:$') { $path += $slash }
    foreach ($part in '', 'LIVE', 'StarCitizen/LIVE', 'Roberts Space Industries/StarCitizen/LIVE') {
        $try = if ($part) { Join-Path $path $part } else { $path }
        if (Test-Path -LiteralPath (Join-Path $try 'build_manifest.id') -PathType Leaf) { return (Get-Item -LiteralPath $try).FullName }
    }
}
# Places to look, the surest first.
function Get-Guesses {
    if ($settings.manifest) {
        $manifest = [string]$settings.manifest
        if (![IO.Path]::IsPathRooted($manifest)) { $manifest = Join-Path $here $manifest }
        Split-Path -Parent $manifest
    }
    foreach ($p in Get-Process StarCitizen -ErrorAction SilentlyContinue) {
        # ...\LIVE\Bin64\StarCitizen.exe
        if ($p.Path) { Split-Path -Parent (Split-Path -Parent $p.Path) }
    }
    # The launcher writes down each folder it starts the game from.
    if ($env:APPDATA) {
        $log = Join-Path $env:APPDATA 'rsilauncher/logs/log.log'
        if (Test-Path -LiteralPath $log) {
            $text = @(Get-Content -LiteralPath $log -Tail 20000 -Encoding UTF8) -join "`n"
            $seen = [regex]::Matches($text, '[A-Za-z]:[\\/]+(?:[^\\/:*?"<>|\r\n()]+[\\/]+)*?LIVE(?=[\\/"'')\s]|$)', 'Multiline')
            for ($i = $seen.Count - 1; $i -ge 0; $i--) { $seen[$i].Value -replace '[\\/]+', $slash }
        }
    }
    Split-Path -Parent $here
    foreach ($drive in Get-PSDrive -PSProvider FileSystem) {
        foreach ($part in 'Program Files/Roberts Space Industries', 'Roberts Space Industries', 'Games/Roberts Space Industries', 'Games/StarCitizen', 'Games', '') {
            if ($part) { Join-Path $drive.Root $part } else { $drive.Root }
        }
    }
}
# Only at the address that was picked. All of them at once would make Windows
# ask about the firewall.
function Test-Port([int]$Number) {
    $probe = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Parse($Address), $Number)
    try { $probe.Start(); $true } catch { $false } finally { $probe.Stop() }
}
# Another Dogleg on this PC: running, or named by the Start menu.
function Find-Other {
    foreach ($p in Get-Process dogleg -ErrorAction SilentlyContinue) {
        if ($p.Path -and !$p.Path.StartsWith($here + $slash, 'OrdinalIgnoreCase')) { return $p.Path }
    }
    if ($env:APPDATA) {
        $link = Join-Path $env:APPDATA 'Microsoft/Windows/Start Menu/Programs/Dogleg.lnk'
        if (Test-Path -LiteralPath $link) {
            $target = (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath
            if ($target -and !$target.StartsWith($here + $slash, 'OrdinalIgnoreCase')) { return $target }
        }
    }
}

Write-Host 'Dogleg setup' -ForegroundColor Cyan
Write-Host 'Unofficial fan project, not endorsed or supported by Roberts Space Industries or Cloud Imperium Games.'
foreach ($p in Get-Process dogleg -ErrorAction SilentlyContinue) {
    if ($p.Path -and $p.Path.StartsWith($here + $slash, 'OrdinalIgnoreCase')) { throw 'This Dogleg is running. Close it, then run Setup again.' }
}
# Windows marks the files of a downloaded zip, and then asks about each script.
if ($env:OS -eq 'Windows_NT') {
    Get-ChildItem -LiteralPath $here -File | Where-Object { $_.Extension -in '.ps1', '.cmd' -or $_.Name -eq 'Dogleg.exe' } | Unblock-File -ErrorAction SilentlyContinue
    Get-ChildItem -LiteralPath (Join-Path $here 'scripts') -File -Filter *.ps1 | Unblock-File -ErrorAction SilentlyContinue
}
$first = !(Test-Path -LiteralPath $file)
$settings = if ($first) { [pscustomobject]@{} } else { [IO.File]::ReadAllText($file) | ConvertFrom-Json }

# 1. The game.
Write-Host ''
if ($Game) {
    $live = Find-Live $Game
    if (!$live) { throw "No Star Citizen LIVE folder in '$Game'." }
} else {
    $live = $null
    foreach ($guess in Get-Guesses) { $live = Find-Live $guess; if ($live) { break } }
    if ($live) { Write-Host "Found the game in $live"; $ask = 'Press Enter to use it, or type another folder' }
    else { $ask = 'Star Citizen was not found. Type its folder, the one that holds LIVE' }
    while ($true) {
        $typed = Read-Host $ask
        if (!$typed -and $live) { break }
        $try = Find-Live $typed
        if ($try) { $live = $try; break }
        Write-Host "No LIVE folder with a build_manifest.id in '$typed'." -ForegroundColor Yellow
    }
}
Write-Host "Game folder: $live"
$branch = ([IO.File]::ReadAllText((Join-Path $live 'build_manifest.id')) | ConvertFrom-Json).Data.Branch
if ($branch -ne 'sc-alpha-5.0.0') {
    Write-Host "This Dogleg is for sc-alpha-5.0.0 and your game is $branch. It will not connect until there is a newer Dogleg." -ForegroundColor Yellow
}

# 2. Who can open the pages.
if (!$Address) {
    $Address = if ($settings.bind) { $settings.bind } else { '127.0.0.1' }
    while ($true) {
        $ips = @()
        if (Get-Command Get-NetConnectionProfile -ErrorAction SilentlyContinue) {
            $ips = @(Get-NetConnectionProfile | Where-Object { $_.NetworkCategory -eq 'Private' } |
                # The network with the router first. Those of virtual machines have none.
                Sort-Object { !(Get-NetRoute -DestinationPrefix '0.0.0.0/0' -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue) } |
                ForEach-Object { Get-NetIPAddress -AddressFamily IPv4 -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue } |
                Where-Object { $_.IPAddress -match '^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.)' } | ForEach-Object { $_.IPAddress })
        }
        if ($ips.Count -or !(Get-Command Get-NetConnectionProfile -ErrorAction SilentlyContinue)) { break }
        Write-Host ''
        Write-Host 'Windows has no network of yours set to Private, so only this PC could open the pages.' -ForegroundColor Yellow
        foreach ($n in Get-NetConnectionProfile) { Write-Host "  $($n.Name) ($($n.InterfaceAlias)) is $($n.NetworkCategory)" }
        Write-Host 'For a tablet or another computer, set your home network to Private, and only a network you trust:'
        Write-Host '  Settings, Network & internet, Properties of the connection, Private network'
        $pick = ([string](Read-Host 'Press Enter to look again, S to open those settings, or 0 for only this PC')).Trim()
        if ($pick -eq '0') { break }
        if ($pick -eq 'S') { Start-Process 'ms-settings:network-status' }
    }
    Write-Host ''
    if ($ips.Count) {
        Write-Host 'Who can open the pages?'
        Write-Host '  0  Only this PC'
        for ($i = 0; $i -lt $ips.Count; $i++) { Write-Host "  $($i + 1)  This PC and paired devices on your home network, at $($ips[$i])" }
        # Most people come for a tablet, and each device still needs a code.
        # An address the PC no longer has is not worth keeping.
        if (!$settings.bind -or $settings.bind -notin @($ips) + '127.0.0.1') { $Address = $ips[0]; $ask = "Type a number, or press Enter for 1 ($Address)" }
        else { $ask = "Type a number, or press Enter to keep $Address" }
        while ($true) {
            # The number or the address itself. Anything else is asked again.
            $pick = ([string](Read-Host $ask)).Trim()
            if (!$pick) { break }
            if ($pick -in '0', '127.0.0.1') { $Address = '127.0.0.1'; break }
            if ($pick -in $ips) { $Address = $pick; break }
            if ($pick -match '^[1-9]\d{0,2}$' -and [int]$pick -le $ips.Count) { $Address = $ips[[int]$pick - 1]; break }
            Write-Host "'$pick' is not in the list. Type one of its numbers or addresses." -ForegroundColor Yellow
        }
        Write-Host $(if ($Address -eq '127.0.0.1') { 'Only this PC can open the pages.' } else { "Paired devices can open the pages at $Address." })
    } else {
        Write-Host 'Only this PC can open the pages. To let a tablet in later, set your home network to Private in Windows, then pick it in the menu of the tray icon under Network address.'
        $Address = '127.0.0.1'
    }
}

# 3. A second Dogleg on this PC keeps its own port and its own backups.
$other = Find-Other
if ($other) { Write-Host "Another Dogleg is installed on this PC: $other. This one stays apart from it. Run one at a time." -ForegroundColor Yellow }
if (!$Port) {
    $Port = if ($settings.port) { $settings.port } elseif ($other) { 4193 } else { 4183 }
    while (!(Test-Port $Port)) { $Port++ }
}
$folder = $settings.backup.folder
if ($first -and !$folder -and $env:USERPROFILE) {
    # The name Dogleg would choose by itself. Taken means another copy's.
    $name = Split-Path -Leaf $here
    $base = Join-Path $env:USERPROFILE $(if ($name -eq 'Dogleg') { 'Dogleg backups' } else { "Dogleg backups ($name)" })
    $folder = $base
    for ($n = 2; Test-Path -LiteralPath $folder; $n++) { $folder = "$base $n" }
}

$values = [ordered]@{
    bind     = $Address
    port     = $Port
    recorder = [pscustomobject]@{ hours = 24; mib = 256 }
    manifest = (Join-Path $live 'build_manifest.id') -replace '\\', '/'
}
if ($folder) { $values.backup = [pscustomobject]@{ folder = $folder } }
foreach ($p in $settings.PSObject.Properties) { if ($p.Name -notin 'bind', 'port', 'manifest', 'backup') { $values[$p.Name] = $p.Value } }
# Plain ASCII, so that every version of PowerShell reads folder names alike.
$json = [regex]::Replace(($values | ConvertTo-Json -Depth 8), '[^\x00-\x7f]', { param($c) '\u{0:x4}' -f [int][char]$c.Value })
[IO.File]::WriteAllText($file, $json)
Write-Host 'Saved config.local.json.'

# 4. The game's passphrase.
$null = New-Item -ItemType Directory -Force $local
$saved = Join-Path $local 'telemetry.dpapi'
if (!$NoPassphrase) {
    . (Join-Path $here 'scripts/credential.ps1')
    Write-Host ''
    Write-Host 'In the game, open Options, then Comms, FOIP, VR & Head Tracking, and copy the Game Telemetry Passphrase.'
    $keep = if (Test-Path -LiteralPath $saved) { 'keep the saved one' } else { 'skip this for now' }
    $secret = Read-Host "Paste it here, or press Enter to $keep" -AsSecureString
    if ($secret.Length) { Save-DoglegPassphrase $secret $saved; Write-Host 'Saved, encrypted for your Windows account.' }
}

# 5. The program.
if (!(Test-Path -LiteralPath (Join-Path $local 'dogleg.exe')) -or !(Test-Path -LiteralPath (Join-Path $here 'Dogleg.exe')) -or !(Test-Path -LiteralPath (Join-Path $here 'dist/index.html'))) {
    Write-Host ''
    Write-Host 'Dogleg has to be built once. That downloads about 1 GB of build tools into this folder and takes a while.'
    if ($NoPassphrase -or (Read-Host 'Build it now? Y/n') -match '^\s*n') {
        Write-Host 'Later: run .\scripts\bootstrap.ps1 and then .\scripts\build.ps1'
        return
    }
    & (Join-Path $here 'scripts/bootstrap.ps1')
    & (Join-Path $here 'scripts/build.ps1')
}
# 6. Windows Firewall. It blocks a program whose question was missed or
# cancelled, and then no other device gets an answer.
if ($Address -ne '127.0.0.1' -and !$NoPassphrase -and $env:OS -eq 'Windows_NT') {
    . ([scriptblock]::Create([IO.File]::ReadAllText((Join-Path $here 'src/app/firewall.ps1'))))
    $exe = Join-Path $local 'dogleg.exe'
    if ((Get-DoglegWall $exe $Address $Port) -ne 'open') {
        Write-Host ''
        Write-Host 'Windows Firewall does not let your other devices in yet.'
        if ((Read-Host 'Let them in, on private networks only? Windows asks for an administrator. Y/n') -notmatch '^\s*n') {
            try { Request-DoglegWall $exe } catch { Write-Host 'Windows did not allow it.' -ForegroundColor Yellow }
        }
        if ((Get-DoglegWall $exe $Address $Port) -eq 'open') { Write-Host 'Done. Your devices can come in.' }
        else { Write-Host 'Other devices cannot open the pages yet. The menu of the tray icon can let them in later.' -ForegroundColor Yellow }
    }
}
$scheme = if ($Address -eq '127.0.0.1') { 'http' } else { 'https' }
Write-Host ''
Write-Host "Ready. Double-click Dogleg.exe. It runs in the system tray, beside the clock, and its page is ${scheme}://${Address}:$Port/" -ForegroundColor Green
if (!(Test-Path -LiteralPath $saved)) { Write-Host 'It cannot read the game yet: run Setup again once you have the passphrase.' -ForegroundColor Yellow }
