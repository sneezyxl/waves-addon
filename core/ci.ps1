$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot/rust"
try {
    if (Get-Command node -ErrorAction SilentlyContinue) {
        node --check src/host.js
        if ($LASTEXITCODE) { throw 'Host syntax check failed' }
        node src/timing.test.js
        if ($LASTEXITCODE) { throw 'Timing regression failed' }
    }
    cargo test --locked -- --show-output
    if ($LASTEXITCODE) { throw 'Rust tests failed' }
    cargo build --locked
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    ./smoke.ps1 -Exe ./target/debug/waves.exe
} finally {
    Pop-Location
}
