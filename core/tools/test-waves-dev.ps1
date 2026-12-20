$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/WavesDev.ps1"
$root = [IO.Directory]::CreateTempSubdirectory('waves-test-').FullName
$fixture = @{ history=@(); runs=@(); downloads=0; running=$false; launches=@(); assets=@{} }
function Assert-Waves($Condition,$Label) {
    if (!$Condition) { throw "Failed: $Label" }
    Write-Host "PASS $Label"
}
function Add-WavesFixture($Letter,$Id,$Event='push') {
    $sha = "$Letter" * 40
    $fixture.history = @(@{sha=$sha}) + $fixture.history
    $run = @{id=$Id; head_sha=$sha; head_branch='main'; head_repository=@{full_name=$repo}
        event=$Event; conclusion='success'}
    $fixture.runs += $run
    $fixture.assets["$Id"] = @{name='Waves-Rust-Windows-x64'; expired=$false; workflow_run=$run
        digest="sha256:$((Get-FileHash $zipFile).Hash)"; id=$Id}
}
function Invoke-WavesApi($Endpoint,$Destination) {
    if ($fixture.offline) { throw 'Offline' }
    switch -Wildcard ($Endpoint) {
        'commits*' { $fixture.history }
        'actions/workflows/*' { @{workflow_runs=$fixture.runs} }
        'actions/runs/*' { @{artifacts=@($fixture.assets[$Endpoint.Split('/')[2]])} }
        'compare/*' { @{status='ahead'} }
        'actions/artifacts/*' {
            $fixture.downloads++
            Copy-Item $zipFile $Destination
        }
        default { throw "Unknown endpoint $Endpoint" }
    }
}
function Test-WavesRunning { $fixture.running }
function Start-WavesPlayer($Build) {
    $fixture.launches += $Build.run
    if ((Get-FileHash (Get-WavesExe $Build)).Hash -ne $Build.hash) { throw 'Corrupt' }
    if ($Build.run -eq $fixture.fail) { throw 'Simulated startup failure' }
}
function Read-WavesState { Get-Content (Join-Path $root state.json) -Raw | ConvertFrom-Json }
try {
    $package = New-Item -ItemType Directory -Path "$root/pkg"
    $zipFile = "$root/build.zip"
    Set-Content "$package/Waves.exe" 'dummy'
    Set-Content "$package/README.md" 'readme'
    [IO.Compression.ZipFile]::CreateFromDirectory($package.FullName,$zipFile)
    Add-WavesFixture a 1
    Add-WavesFixture b 2 'pull_request'
    Invoke-WavesLaunch
    Invoke-WavesLaunch
    Assert-Waves ($fixture.downloads -eq 1 -and (Read-WavesState).current.run -eq 1) 'Exclude PR and reuse cache'
    Add-WavesFixture c 3 'workflow_dispatch'
    Invoke-WavesLaunch
    Assert-Waves ((Read-WavesState).previous.run -eq 1 -and (Read-WavesState).current.run -eq 3) 'Bot merge and reordered runs'
    $fixture.offline = $true
    Invoke-WavesLaunch
    Assert-Waves ($fixture.launches[-1] -eq 3) 'Offline cache'
    $fixture.offline = $false
    Add-WavesFixture d 4
    $fixture.fail = 4
    Invoke-WavesLaunch
    Invoke-WavesLaunch
    Assert-Waves ($fixture.launches[-1] -eq 3 -and $fixture.downloads -eq 3 -and (Read-WavesState).failed -eq ('d'*40)) 'Bad startup quarantined'
    Add-WavesFixture e 5
    $fixture.assets['5'].digest = 'invalid'
    Invoke-WavesLaunch
    Assert-Waves ($fixture.launches[-1] -eq 3 -and !(Test-Path "$root/incoming.zip")) 'Bad digest rejected'
    $Rollback = $true
    Invoke-WavesLaunch
    $Rollback = $false
    Invoke-WavesLaunch
    Assert-Waves ($fixture.launches[-1] -eq 1 -and (Read-WavesState).paused) 'Pinned rollback'
    $Resume = $true
    Add-WavesFixture f 6
    Invoke-WavesLaunch
    $Resume = $false
    Assert-Waves ($fixture.launches[-1] -eq 6 -and !(Read-WavesState).paused) 'Resume'
    $fixture.running = $true
    $blocked = $false
    try { Invoke-WavesLaunch } catch { $blocked = $_.Exception.Message -like 'Waves is already*' }
    Assert-Waves $blocked 'Leave open player alone'
    $fixture.running = $false
    $fixture.fail = 6
    Invoke-WavesLaunch
    Assert-Waves ((Read-WavesState).current.run -eq 1 -and (Read-WavesState).paused) 'Cached startup failure rolls back'
} finally {
    Remove-Item -LiteralPath $root -Recurse -Force
}
