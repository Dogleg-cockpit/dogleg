. "$PSScriptRoot\env.ps1"
npm.cmd ci --no-fund
if ($LASTEXITCODE) { throw 'npm ci failed' }
npm.cmd run build
if ($LASTEXITCODE) { throw 'UI build failed' }
cargo build --locked
if ($LASTEXITCODE) { throw 'Rust build failed' }
node scripts/notices.mjs
if ($LASTEXITCODE) { throw 'Licenses could not be collected' }
New-Item -ItemType Directory .local -Force | Out-Null
Copy-Item -LiteralPath target/debug/dogleg.exe -Destination .local/dogleg.exe -Force
Copy-Item -LiteralPath target/debug/dogleg-app.exe -Destination Dogleg.exe -Force
strip.exe .local/dogleg.exe Dogleg.exe
if ($LASTEXITCODE) { throw 'The programs could not be stripped' }
