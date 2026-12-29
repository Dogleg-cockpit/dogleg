$ErrorActionPreference='Stop'
Set-Location "$PSScriptRoot\.."
$env:CARGO_HOME="$PWD\.tools\cargo"
$env:RUSTUP_HOME="$PWD\.tools\rust"
$env:Path="$env:CARGO_HOME\bin;$PWD\.tools\mingw64\bin;$PWD\.tools\protoc\bin;$PWD\.tools\node;$env:Path"
$env:npm_config_cache="$PWD\.tools\npm-cache"

$env:CARGO_BUILD_JOBS='6'


