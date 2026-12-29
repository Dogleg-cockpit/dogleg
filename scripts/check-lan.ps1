# Query only the public certificate and confirm access is denied before pairing.
param([int]$TestPort=0)
$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot\.."
$cfg=Get-Content config.local.json -Raw | ConvertFrom-Json
$ip=[ipaddress]::Parse($cfg.bind)
if ($ip.AddressFamily -ne 'InterNetwork' -or !($ip.IPAddressToString -match '^(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.)')) {throw 'Expected a private LAN IPv4 address'}
$port=if ($TestPort -eq 44173) {44173} else {[int]$cfg.port}
$socket=[Net.Sockets.TcpClient]::new()
try {
    $socket.Connect($ip,$port)
    # This probe reads the ephemeral public certificate. No credentials or cookies are sent.
    $tls=[Net.Security.SslStream]::new($socket.GetStream(),$false,({$true} -as [Net.Security.RemoteCertificateValidationCallback]))
    $tls.ReadTimeout=5000
    $tls.AuthenticateAsClient($ip.IPAddressToString)
    $hash=[Security.Cryptography.SHA256]::Create()
    $fingerprint=[BitConverter]::ToString($hash.ComputeHash($tls.RemoteCertificate.GetRawCertData())).Replace('-',':')
    $hash.Dispose()
    Write-Output "https://${ip}:$port"
    Write-Output "Certificate SHA-256 $fingerprint"
    $message=[Text.Encoding]::ASCII.GetBytes("GET /api/actions HTTP/1.1`r`nHost: ${ip}:$port`r`nConnection: close`r`n`r`n")
    $tls.Write($message,0,$message.Length)
    $status=([IO.StreamReader]::new($tls)).ReadLine()
    if ($status -notmatch '^HTTP/1\.1 401 ') {throw 'Unexpected response from the pairing guard'}
    Write-Output 'HTTPS reachable from this PC. The API rejects unpaired requests.'
} finally {
    if ($tls) { $tls.Dispose() }
    $socket.Dispose()
}
