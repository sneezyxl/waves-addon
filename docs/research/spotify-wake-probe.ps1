# Research only. Default runs a disposable-window test without touching Spotify.
[CmdletBinding()]
param(
    [ValidateSet('SelfTest','Baseline','Wake','Park')][string]$Mode = 'SelfTest',
    [ValidateLength(1,100)][string]$Term = 'daft punk'
)
$ErrorActionPreference = 'Stop'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$work = New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot ('build\' + [guid]::NewGuid()))
$exe = Join-Path $work.FullName 'WakeProbe.exe'
$refs = 'UIAutomationClient','UIAutomationTypes','WindowsBase' | ForEach-Object {
    '/reference:' + (Join-Path $framework "WPF\$_.dll")
}
& "$framework\csc.exe" /nologo /target:exe "/out:$exe" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll @refs "$PSScriptRoot\WakeProbe.cs"
if ($LASTEXITCODE -ne 0) { throw 'Probe compilation failed.' }
if ($Mode -eq 'SelfTest') { & $exe SelfTest } else { & $exe $Mode $Term }
if ($LASTEXITCODE -ne 0) { throw "Probe stopped (exit $LASTEXITCODE). Check the report above." }
