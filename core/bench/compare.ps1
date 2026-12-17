$ErrorActionPreference='Stop'
dotnet publish Waves.Core.csproj -c Release -r win-x64 --self-contained true -p:Portable=true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -p:DebugType=None -o bench/csharp
if ($LASTEXITCODE) { throw 'publish failed' }
Push-Location $PSScriptRoot
$env:WAVES_BENCH='1'
function Get-WavesSample([int]$root) {
    $rows = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR ProcessId=$root" -Property ProcessId,ParentProcessId,PrivatePageCount,KernelModeTime,UserModeTime,WorkingSetSize
    $ids = @($root)
    do {
        $prev = $ids.Count
        $ids += @($rows | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object { $_.ProcessId })
    } while ($prev -lt $ids.Count)
    $tree = @($rows | Where-Object { $_.ProcessId -in $ids })
    $hostRow = $tree | Where-Object { $_.ProcessId -eq $root }
    if (!$hostRow -or $tree.Count -lt 2) { throw "Incomplete tree $root" }
    $cpu = ($tree | ForEach-Object { ([double]$_.KernelModeTime + [double]$_.UserModeTime)/10000 } | Measure-Object -Sum).Sum
    [pscustomobject]@{hostMB=$hostRow.PrivatePageCount/1MB; totalMB=($tree|Measure-Object PrivatePageCount -Sum).Sum/1MB; cpu=$cpu; count=$tree.Count; ids=($ids | Sort-Object) -join ','}
}
function Measure-Waves([string]$name,[string]$exe,[int]$seconds) {
    if(Test-Path ready.txt){Remove-Item -LiteralPath ready.txt}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $proc=Start-Process -FilePath (Resolve-Path $exe).Path -WorkingDirectory $PWD.Path -PassThru -WindowStyle Hidden
    try {
        while(!(Test-Path ready.txt)) {
            if ($proc.HasExited -or $clock.ElapsedMilliseconds -gt 30000){throw "No ready signal from $name"}
            Start-Sleep -Milliseconds 10
        }
        $ms=$clock.ElapsedMilliseconds
        if (!$seconds){Write-Host "BENCHMARK warm $name $ms";return}
        Start-Sleep -Seconds 2
        $before=Get-WavesSample $proc.Id
        $start=$clock.ElapsedMilliseconds
        Start-Sleep -Seconds $seconds
        $after=Get-WavesSample $proc.Id
        $duration=$clock.ElapsedMilliseconds-$start
        $cpu=if($before.ids -eq $after.ids){[math]::Round(($after.cpu-$before.cpu)*100/$duration,3)}else{'unstable'}
        Write-Host ("BENCHMARK {0} readyMs={1} hostMiB={2:N1} treeMiB={3:N1} processes={4} oneCorePct={5}" -f $name,$ms,$after.hostMB,$after.totalMB,$after.count,$cpu)
    } finally {if(!$proc.HasExited){$proc.Kill($true);$proc.WaitForExit()}}
}
try {
    $cs='csharp/Waves.exe'
    $rs='target/release/waves-bench.exe'
    Measure-Waves CSharp $cs 0
    rustc --version
    cargo build --release --quiet
    if($LASTEXITCODE){throw 'Cargo failed'}
    foreach($file in $cs,$rs){
        $zip=$file+'.zip'
        Compress-Archive -Path $file -DestinationPath $zip -Force
        Write-Host "BENCHMARK $file raw=$((Get-Item $file).Length) zipped=$((Get-Item $zip).Length)"
    }
    Measure-Waves Rust $rs 0
    foreach($name in 'CSharp','Rust','Rust','CSharp','CSharp','Rust') {
        $file = if($name -eq 'Rust'){$rs}else{$cs}
        Measure-Waves $name $file 10
    }
} finally { Pop-Location }
