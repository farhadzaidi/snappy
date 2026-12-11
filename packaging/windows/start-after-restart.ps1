# Run by the MSI once it has installed: starts Snappy again, without opening its window, when
# stop-for-restart.ps1 stopped it.
$mark = Join-Path $env:TEMP 'snappy-restart'
if (-not (Test-Path -LiteralPath $mark)) { exit 0 }
Remove-Item -LiteralPath $mark -Force
Start-Process -FilePath (Join-Path $env:LOCALAPPDATA 'Programs\Snappy\snappy.exe') -ArgumentList '--background'
