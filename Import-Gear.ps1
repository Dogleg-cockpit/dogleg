# Take a local snapshot of selected, previously reported personal attachments.
[CmdletBinding()]
param([switch]$Clear)
$ErrorActionPreference='Stop'
$dest=Join-Path $PSScriptRoot '.local\gear.dpapi'
if($Clear){
  if(Test-Path -LiteralPath $dest){Remove-Item -LiteralPath $dest}
  return
}
Add-Type -AssemblyName System.Security
$config=Join-Path $PSScriptRoot 'config.local.json'
$manifest=if(Test-Path -LiteralPath $config){(Get-Content -LiteralPath $config -Raw|ConvertFrom-Json).manifest}else{'../StarCitizen/LIVE/build_manifest.id'}
if(![IO.Path]::IsPathRooted($manifest)){$manifest=Join-Path $PSScriptRoot $manifest}
$source=Join-Path (Split-Path -Parent $manifest) 'Game.log'
$slots=@{}
$player=$null
$stamp=(Get-Item -LiteralPath $source).LastWriteTimeUtc.ToString('o')
$stream=[IO.File]::Open($source,'Open','Read',[IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
$reader=[IO.StreamReader]::new($stream)
try {
  while($null -ne ($line=$reader.ReadLine())){
    if($line -notmatch '<AttachmentReceived> Player\[([^\]]+)\] Attachment\[[^,]+, ([A-Za-z0-9_]{1,96}), [^\]]+\] Status\[persistent\] Port\[(Armor_(?:Helmet|Torso|Arms|Legs|Undersuit)|backpack|wep_(?:sidearm|stocked_[123])|weapon_attach_hand_(?:right|left)|utility_attach_[12])\]'){continue}
    if($null -eq $player){$player=$Matches[1]}
    if($player -cne $Matches[1]){throw 'More than one player in gear records. Snapshot unchanged.'}
    $slots[$Matches[3]]=$Matches[2]
  }
} finally {$reader.Dispose()}
if(!$slots.Count){throw 'No personal gear attachments in this log. Snapshot unchanged.'}
$bytes=[Text.Encoding]::UTF8.GetBytes((@{at=$stamp;slots=$slots}|ConvertTo-Json -Compress))
$sealed=[Security.Cryptography.ProtectedData]::Protect($bytes,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
[IO.Directory]::CreateDirectory((Split-Path $dest))|Out-Null
[IO.File]::WriteAllBytes($dest,$sealed)
Write-Host "Saved $($slots.Count) last-reported slots for the Flight suit display."
