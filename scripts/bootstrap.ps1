. "$PSScriptRoot\env.ps1"
function Get-VerifiedTool($Url,$File,$Digest) {
    $dest = Join-Path "$PWD\.tools" $File
    if (!(Test-Path $dest)) {
        curl.exe -fsSL $Url -o $dest
        if ($LASTEXITCODE) { throw "Cannot download $File" }
    }
    if ((Get-FileHash -LiteralPath $dest).Hash -ne $Digest) { throw "Checksum mismatch for $File" }
}
New-Item -ItemType Directory -Force .tools | Out-Null
Get-VerifiedTool 'https://static.rust-lang.org/rustup/archive/1.29.4/x86_64-pc-windows-gnu/rustup-init.exe' rustup-init.exe 3363F8D4543CB7FC4FCCD01ACFD3CAB48D17D6C2243E4FD8E8CC82DB71AD5DEF
Get-VerifiedTool 'https://nodejs.org/dist/v22.16.0/node-v22.16.0-win-x64.zip' n.zip 21C2D9735C80B8F86DAB19305AA6A9F6F59BBC808F68DE3EEF09D5832E3BFBBD
Get-VerifiedTool 'https://github.com/protocolbuffers/protobuf/releases/download/v32.0/protoc-32.0-win64.zip' p.zip 89C178E9F878CB6DD561F677688E1EB2E757CB9AC84AE30B64436BAC19646996
Get-VerifiedTool 'https://github.com/brechtsanders/winlibs_mingw/releases/download/16.2.0posix-23.1.3-14.0.0-ucrt-r3/winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64ucrt-14.0.0-r3.zip' m.zip 3C69305081E4A647144339A936244FCF7D3D9E558319E1AD7BE2CD2886D4B6A1
if (!(Test-Path .tools/node/node.exe)) {
    tar.exe -xf .tools/n.zip -C .tools
    Rename-Item .tools/node-v22.16.0-win-x64 node
}
if (!(Test-Path .tools/protoc/bin/protoc.exe)) {
    New-Item -ItemType Directory -Force .tools/protoc | Out-Null
    tar.exe -xf .tools/p.zip -C .tools/protoc
}
if (!(Test-Path .tools/mingw64/bin/gcc.exe)) { tar.exe -xf .tools/m.zip -C .tools }
if (!(Test-Path .tools/cargo/bin/cargo.exe)) {
    ./.tools/rustup-init.exe -y --no-modify-path --profile minimal --default-host x86_64-pc-windows-gnu --default-toolchain 1.100.1 --component rustfmt
    if ($LASTEXITCODE) { throw 'Rust installation failed' }
}
rustc --version
node --version
protoc --version
gcc -dumpversion
