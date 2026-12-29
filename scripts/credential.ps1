if ($PSVersionTable.PSEdition -eq 'Desktop') { Add-Type -AssemblyName System.Security }
function Save-DoglegPassphrase([SecureString]$Secret, [string]$Path) {
    if (!$Secret -or !$Secret.Length) { throw 'Empty passphrase. Saved value unchanged.' }
    $ptr=[Runtime.InteropServices.Marshal]::SecureStringToBSTR($Secret)
    try {
        $bytes=New-Object byte[] ($Secret.Length*2)
        [Runtime.InteropServices.Marshal]::Copy($ptr,$bytes,0,$bytes.Length)
        $encrypted=[Security.Cryptography.ProtectedData]::Protect($bytes,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
        [IO.File]::WriteAllBytes($Path,$encrypted)
    } finally {
        if ($bytes) { [Array]::Clear($bytes,0,$bytes.Length) }
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr)
    }
}
function Start-DoglegLive([string]$Binary,[string]$Path,[string]$Arguments='--live') {
    $info=New-Object Diagnostics.ProcessStartInfo
    $info.FileName=$Binary
    $info.WorkingDirectory=(Get-Location).Path
    $info.UseShellExecute=$false
    $info.Arguments=$Arguments
    $name='DOGLEG_TELEMETRY_PASSPHRASE'
    if (!$env:DOGLEG_TELEMETRY_PASSPHRASE -and (Test-Path -LiteralPath $Path)) {
        $bytes=[Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($Path),$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)
        try { $info.EnvironmentVariables[$name]=[Text.Encoding]::Unicode.GetString($bytes) }
        finally { [Array]::Clear($bytes,0,$bytes.Length) }
    }
    try { $child=[Diagnostics.Process]::Start($info) }
    finally { $info.EnvironmentVariables.Remove($name) }
    try { $child.WaitForExit(); if($child.ExitCode -ne 0){throw "LIVE exited with status $($child.ExitCode)"} }
    finally { $child.Dispose() }
}
