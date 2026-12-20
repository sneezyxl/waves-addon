#requires -Version 7.2
param([switch]$Install, [switch]$Rollback, [switch]$Resume, [switch]$Shortcut)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA WavesDev
$repo = 'sneezyxl/waves-addon'

function Invoke-WavesApi($Endpoint, $Destination) {
    $info = [Diagnostics.ProcessStartInfo]::new((Get-Command gh.exe -CommandType Application | Select-Object -First 1).Source)
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.Environment['GH_PROMPT_DISABLED'] = '1'
    foreach ($arg in 'api','--hostname','github.com',"repos/$repo/$Endpoint") {
        $info.ArgumentList.Add($arg)
    }
    $file = $null
    $process = [Diagnostics.Process]::Start($info)
    try {
        if ($Destination) {
            $file = [IO.File]::Create($Destination)
            $read = $process.StandardOutput.BaseStream.CopyToAsync($file)
        } else {
            $read = $process.StandardOutput.ReadToEndAsync()
        }
        if (!$process.WaitForExit($(if ($Destination) {60000} else {10000}))) {
            $process.Kill($true)
            throw 'GitHub request timed out.'
        }
        $result = $read.GetAwaiter().GetResult()
        if ($process.ExitCode) { throw 'GitHub request failed. Check gh auth status and connectivity.' }
        if (!$Destination) { $result | ConvertFrom-Json }
    } finally {
        if ($file -is [IO.FileStream]) { $file.Dispose() }
        $process.Dispose()
    }
}

function Find-WavesBuild($State) {
    $runs = (Invoke-WavesApi 'actions/workflows/windows.yml/runs?branch=main&per_page=100').workflow_runs
    $history = @(Invoke-WavesApi 'commits?sha=main&per_page=100')
    $eligible = @($runs | Where-Object {
        $_.head_branch -eq 'main' -and $_.event -in 'push','workflow_dispatch' -and
        $_.head_repository.full_name -eq $repo -and $_.conclusion -eq 'success'
    })
    foreach ($commit in $history) {
        $sha = $commit.sha
        if ($sha -notmatch '^[0-9a-f]{40}$') { throw 'Invalid main commit.' }
        if ($sha -eq $State.failed) { Write-Warning 'Skipping failed build. Use -Resume to retry.'; return }
        if ($sha -eq $State.current.sha) {
            if ($sha -ne $history[0].sha) { Write-Host 'No newer successful Windows build found.' }
            return
        }
        foreach ($run in $eligible) {
            if ($run.head_sha -ne $sha) { continue }
            if ($State.current) {
                $comparison = Invoke-WavesApi "compare/$($State.current.sha)...$sha"
                if ($comparison.status -ne 'ahead') { throw 'Refusing a downgrade or divergent build.' }
            }
            $assets = (Invoke-WavesApi "actions/runs/$($run.id)/artifacts").artifacts
            foreach ($asset in $assets) {
                if ($asset.name -eq 'Waves-Rust-Windows-x64' -and !$asset.expired -and
                    $asset.workflow_run.id -eq $run.id -and $asset.workflow_run.head_sha -eq $sha) {
                    return @{sha=$sha; run=$run.id; id=$asset.id; digest=$asset.digest}
                }
            }
        }
    }
    throw 'No eligible Windows artifact in recent main history.'
}

function Get-WavesExe($Build) {
    if ($Build.sha -notmatch '^[0-9a-f]{40}$') { throw 'Invalid version path.' }
    Join-Path $root "versions/$($Build.sha)/Waves.exe"
}

function Save-WavesPackage($Build) {
    $exe = Get-WavesExe $Build
    $dir = Split-Path $exe
    $zip = Join-Path $root 'incoming.zip'
    $temp = Join-Path $root 'incoming.exe'
    try {
        Invoke-WavesApi "actions/artifacts/$($Build.id)/zip" $zip
        if ("sha256:$((Get-FileHash -LiteralPath $zip).Hash)" -ne $Build.digest) {
            throw 'GitHub artifact digest mismatch.'
        }
        $archive = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            $entry = $archive.GetEntry('Waves.exe')
            if (!$entry -or $entry.Length -lt 1 -or $entry.Length -gt 100MB -or
                $archive.Entries.Count -ne 2 -or !$archive.GetEntry('README.md')) {
                throw 'Unexpected Windows package.'
            }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$temp,$true)
        } finally { $archive.Dispose() }
        $Build.hash = (Get-FileHash -LiteralPath $temp).Hash
        [void][IO.Directory]::CreateDirectory($dir)
        [IO.File]::Move($temp,$exe,$true)
    } finally {
        [IO.File]::Delete($zip)
        [IO.File]::Delete($temp)
    }
}

function Start-WavesPlayer($Build) {
    $exe = Get-WavesExe $Build
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $Build.hash) { throw 'Cached player changed.' }
    $id = [guid]::NewGuid().ToString('N')
    $signal = Join-Path ([IO.Path]::GetTempPath()) "waves-$id.ready"
    $info = [Diagnostics.ProcessStartInfo]::new($exe)
    $info.WorkingDirectory = Split-Path $exe
    $info.UseShellExecute = $false
    $info.Environment['WAVES_DEV_READY'] = $id
    Write-Host "Waves Dev $($Build.sha.Substring(0,8)) | run $($Build.run)"
    $player = [Diagnostics.Process]::Start($info)
    try {
        for ($i=0; $i -lt 300; $i++) {
            if ($player.WaitForExit(100)) { throw 'Player exited before startup completed.' }
            if ([IO.File]::Exists($signal) -and !$player.WaitForExit(500)) { return }
        }
        throw 'Startup not confirmed. Quit the unconfirmed player before relaunching.'
    } finally {
        $player.Dispose()
        [IO.File]::Delete($signal)
    }
}

function Save-WavesState($State) {
    $filePath = Join-Path $root state.json
    [IO.File]::WriteAllText("$filePath.tmp",($State | ConvertTo-Json -Depth 5))
    [IO.File]::Move("$filePath.tmp",$filePath,$true)
}

function Test-WavesRunning { [bool](Get-Process -Name Waves -ErrorAction SilentlyContinue) }

function Invoke-WavesLaunch {
    if (Test-WavesRunning) { throw 'Waves is already open. Finish any benchmark and quit Waves first.' }
    $path = Join-Path $root state.json
    $state = @{current=$null; previous=$null; failed=$null; paused=$false}
    if (Test-Path -LiteralPath $path) { $state = Get-Content -Raw -LiteralPath $path | ConvertFrom-Json -AsHashtable }
    if ($Rollback) {
        if (!$state.previous) { throw 'No previous build is available.' }
        Start-WavesPlayer $state.previous
        $state.current,$state.previous = $state.previous,$state.current
        $state.paused = $true
        Save-WavesState $state
        return
    }
    if ($Resume) {
        $state.paused = $false
        $state.failed = $null
        Save-WavesState $state
    }
    $candidate = $null
    if (!$state.paused) {
        try {
            $candidate = Find-WavesBuild $state
            if ($candidate) { Save-WavesPackage $candidate }
        } catch {
            Write-Warning $_.Exception.Message
            $candidate = $null
        }
    }
    if ($candidate) {
        try { Start-WavesPlayer $candidate }
        catch {
            $state.failed = $candidate.sha
            Save-WavesState $state
            Write-Warning $_.Exception.Message
            if (Test-WavesRunning) { throw }
            try {
                $failedPath = Get-WavesExe $candidate
                [IO.File]::Delete($failedPath)
                [IO.Directory]::Delete((Split-Path $failedPath))
            } catch { Write-Warning 'Failed version still in use.' }
            $candidate = $null
        }
        if ($candidate) {
            $old = $state.previous
            $state.previous = $state.current
            $state.current = $candidate
            $state.failed = $null
            Save-WavesState $state
            if ($old -and $old.sha -notin @($state.current.sha,$state.previous.sha)) {
                try {
                    $obsolete = Get-WavesExe $old
                    [IO.File]::Delete($obsolete)
                    [IO.Directory]::Delete((Split-Path $obsolete))
                } catch { Write-Warning 'Old version still in use. Cleanup deferred.' }
            }
            return
        }
    }
    if (!$state.current) { throw 'No working build cached. Check gh auth status and the Windows build on main.' }
    if ($state.paused) { Write-Host 'Updates paused. Use -Resume to enable.' }
    try { Start-WavesPlayer $state.current }
    catch {
        if (!$state.previous -or (Test-WavesRunning)) { throw }
        Write-Warning 'Restoring previous build and pausing updates.'
        Start-WavesPlayer $state.previous
        $state.failed = $state.current.sha
        $state.current = $state.previous
        $state.previous = $null
        $state.paused = $true
        Save-WavesState $state
    }
}

if ($MyInvocation.InvocationName -eq '.') { return }
try {
    if (!$Install -and (Test-WavesRunning)) { throw 'Quit Waves before using Waves Dev.' }
    [void][IO.Directory]::CreateDirectory($root)
    $lock = [IO.File]::Open((Join-Path $root launch.lock),'OpenOrCreate','ReadWrite','None')
    try {
        if ($Install) {
            $target = Join-Path $root WavesDev.ps1
            if ($PSCommandPath -ne $target) { Copy-Item -LiteralPath $PSCommandPath -Destination $target }
            $desktop = [Environment]::GetFolderPath('DesktopDirectory')
            $link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $desktop 'Waves Dev.lnk'))
            $link.TargetPath = Join-Path $PSHOME pwsh.exe
            $link.Arguments = '-NoProfile -File "' + $target + '" -Shortcut'
            $link.WorkingDirectory = $root
            $link.Save()
            Write-Host 'Waves Dev shortcut installed.'
        } else { Invoke-WavesLaunch }
    } finally { $lock.Dispose() }
} catch {
    Write-Warning $_.Exception.Message
    if ($Shortcut) { [void](Read-Host 'Press Enter to close') }
    exit 1
}
