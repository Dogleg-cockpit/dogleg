$ErrorActionPreference='Stop'
. "$PSScriptRoot\credential.ps1"
$path=Join-Path $PSScriptRoot "..\.tools\$([guid]::NewGuid()).dpapi"
if ($env:DOGLEG_TELEMETRY_PASSPHRASE) {throw 'Run the isolated test without an environment override'}
$secret=ConvertTo-SecureString 'test-only $ % + = !' -AsPlainText -Force
try {
    Save-DoglegPassphrase $secret $path
    $node=Join-Path $PSScriptRoot '..\.tools\node\node.exe'
    Start-DoglegLive $node $path '-e "process.exit(process.env.DOGLEG_TELEMETRY_PASSPHRASE===''test-only $ % + = !''?0:1)"'
    if ($env:DOGLEG_TELEMETRY_PASSPHRASE) {throw 'Parent unexpectedly inherited child secret'}
    Write-Output 'PASS DPAPI round trip, child environment and parent isolation'
} finally {
    $secret.Dispose()
    if(Test-Path $path){Remove-Item -LiteralPath $path}
}
