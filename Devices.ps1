param([ValidatePattern('^[a-f0-9]{12}$')][string]$Revoke)
$ErrorActionPreference='Stop'
$dir=Join-Path $PSScriptRoot '.local\devices'
if (!(Test-Path $dir)) { Write-Host 'No remembered devices.'; return }
$files=@(Get-ChildItem -LiteralPath $dir -File -Filter '*.json'|Where-Object { $_.BaseName -match '^[a-f0-9]{64}$' })
if($Revoke){
    $targets=@($files|Where-Object {$_.BaseName.StartsWith($Revoke)})
    if($targets.Count -ne 1){throw 'Expected one matching device ID. Run Devices.ps1 to list IDs.'}
    Remove-Item -LiteralPath $targets[0].FullName
    Write-Host "Revoked $Revoke"
    return
}
foreach($file in $files){
    $d=Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8 | ConvertFrom-Json
    [pscustomobject]@{
        Id=$file.BaseName.Substring(0,12)
        Device=$d.name
        Access=if($d.control){'Control'}else{'Display'}
        Mode=if($d.simulated){'Simulation'}else{'LIVE'}
        Expires=[DateTimeOffset]::FromUnixTimeSeconds($d.expires).LocalDateTime
    }
}
