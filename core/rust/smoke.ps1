param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
function Get-WavesSample([int]$root) {
    $rows = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR ProcessId=$root" -Property ProcessId,ParentProcessId,PrivatePageCount,HandleCount,KernelModeTime,UserModeTime,WorkingSetSize
    $ids = @($root)
    do {
        $prev = $ids.Count
        $ids += @($rows | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object { $_.ProcessId })
    } while ($prev -lt $ids.Count)
    $tree = @($rows | Where-Object { $_.ProcessId -in $ids })
    $hostRow = $tree | Where-Object { $_.ProcessId -eq $root }
    if (!$hostRow) { throw "Incomplete tree $root" }
    $cpu = ($tree | ForEach-Object { ([double]$_.KernelModeTime + [double]$_.UserModeTime)/10000 } | Measure-Object -Sum).Sum
    [pscustomobject]@{handles=$hostRow.HandleCount; hostMB=$hostRow.PrivatePageCount/1MB; totalMB=($tree|Measure-Object PrivatePageCount -Sum).Sum/1MB; cpu=$cpu; count=$tree.Count; ids=($ids | Sort-Object) -join ','}
}

$icon = [System.Drawing.Icon]::ExtractAssociatedIcon((Resolve-Path $Exe).Path)
if (!$icon) { throw 'Missing executable icon' }
Write-Host "Executable icon $($icon.Width)x$($icon.Height)"
$icon.Dispose()
$work = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid()))
$nonce = [guid]::NewGuid().ToString('N')
$signal = Join-Path ([IO.Path]::GetTempPath()) "waves-$nonce.ready"
$proc = Start-Process -Environment @{ WAVES_DEV_READY=$nonce } -FilePath (Resolve-Path $Exe).Path -ArgumentList '--smoke' -WorkingDirectory $work.FullName -PassThru -WindowStyle Hidden
try {
    $hidden = @()
    foreach ($phase in 'visible0','hidden0','visible2','hidden2','visible4','hidden4','visible6','hidden6','visible8') {
        $limit = [DateTime]::UtcNow.AddSeconds(45)
        while (!(Test-Path (Join-Path $work.FullName $phase))) {
            if ($proc.HasExited -or [DateTime]::UtcNow -gt $limit) { throw "Rust player failed at $phase. Markers: $((Get-ChildItem $work.FullName -Name) -join ', ')" }
            Start-Sleep -Milliseconds 100
        }
        Start-Sleep -Milliseconds 2800
        if ($phase -eq 'visible0' -and ![IO.File]::Exists($signal)) { throw 'Missing launcher ready signal' }
        $sample = Get-WavesSample $proc.Id
        Write-Host ("WAVES MEM {0} host={1:N2} MiB tree={2:N2} MiB processes={3} hostHandles={4}" -f $phase,$sample.hostMB,$sample.totalMB,$sample.count,$sample.handles)
        if ($phase -like 'hidden*') { $hidden += $sample }
        if ($phase -notlike 'hidden*' -and $sample.count -lt 2) { throw 'Missing WebView2' }
    }
    if (!$proc.WaitForExit(15000) -or $proc.ExitCode -ne 0) { throw 'Rust player exit failed' }
    # Compare two settled samples to the post-warmup baseline. One spike is inconclusive.
    $baseline = $hidden[1]
    foreach ($metric in 'hostMB','totalMB','handles') {
        $limit = @{hostMB=4; totalMB=16; handles=32}[$metric]
        $growth = [Math]::Min([double]$hidden[2].$metric, [double]$hidden[3].$metric) - $baseline.$metric
        Write-Host ("WAVES PERF hidden {0} sustained delta={1:N2} limit={2}" -f $metric,$growth,$limit)
        if ($growth -gt $limit) { throw "Sustained hidden growth in $metric exceeded $limit" }
    }
} finally {
    if (!$proc.HasExited) { $proc.Kill($true) }
    [IO.File]::Delete($signal)
}
