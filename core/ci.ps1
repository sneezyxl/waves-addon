$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot/rust"
try {
    cargo test --locked -- --show-output
    if ($LASTEXITCODE) { throw 'Rust tests failed' }
    cargo test --locked --example fragment_audit
    if ($LASTEXITCODE) { throw 'Offline fragment tests failed' }
    cargo build --locked
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    ./smoke.ps1 -Exe ./target/debug/waves.exe
} finally {
    Pop-Location
}
