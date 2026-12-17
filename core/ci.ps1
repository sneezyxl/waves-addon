$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    dotnet build Waves.Core.csproj --configuration Release
    if ($LASTEXITCODE -ne 0) { throw 'Backend build failed' }
    dotnet run --project Waves.Core.csproj --configuration Release --no-build -- --test ../docs/CONTRACT.md
    if ($LASTEXITCODE -ne 0) { throw 'Backend tests failed' }
    $log = [IO.Path]::GetTempFileName()
    $smoke = Start-Process -FilePath (Resolve-Path './bin/Release/net10.0-windows10.0.19041.0/Waves.exe') -ArgumentList '--smoke' -PassThru -WindowStyle Hidden -RedirectStandardError $log
    if (-not $smoke.WaitForExit(60000)) {
        $smoke.Kill($true)
        throw 'WebView2 smoke test timed out'
    }
    Get-Content $log
    Remove-Item -LiteralPath $log
    if ($smoke.ExitCode -ne 0) { throw "WebView2 smoke failed ($($smoke.ExitCode))" }
    Write-Host 'WebView2 startup, playback, disconnect and reconnect passed.'
} finally {
    Pop-Location
}

Push-Location "$PSScriptRoot/rust"
try {
    cargo fmt
    Get-ChildItem src/*.rs | ForEach-Object {
        Write-Host "SOURCE|$($_.Name)"
        Get-Content $_ | ForEach-Object { Write-Host "LINE|$_" }
    }
    cargo test --locked
    if ($LASTEXITCODE) { throw 'Rust tests failed' }
    cargo build --locked
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    ./smoke.ps1 -Exe ./target/debug/waves.exe
} finally {
    Pop-Location
}
