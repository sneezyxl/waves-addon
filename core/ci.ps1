$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    dotnet build Waves.Core.csproj --configuration Release
    if ($LASTEXITCODE -ne 0) { throw 'Backend build failed' }
    dotnet run --project Waves.Core.csproj --configuration Release --no-build -- --test ../docs/CONTRACT.md
    if ($LASTEXITCODE -ne 0) { throw 'Backend tests failed' }
} finally {
    Pop-Location
}
