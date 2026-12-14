# Run by the MSI once it has installed, and by its rollback when the install fails or is
# cancelled: starts Snappy again, without opening its window, when stop-for-restart.ps1 stopped
# it. It starts the program in the folder the package installed into, or else the one that was
# stopped, which a rollback puts back.
$RestartMark = Join-Path $env:TEMP 'snappy-restart'
if (-not (Test-Path -LiteralPath $RestartMark)) { exit 0 }
$stopped = Get-Content -LiteralPath $RestartMark -TotalCount 1 -ErrorAction SilentlyContinue
Remove-Item -LiteralPath $RestartMark -Force
$folder = (Get-ItemProperty -LiteralPath 'HKCU:\Software\Snappy' -ErrorAction SilentlyContinue).InstallFolder
$installed = if ($folder) { Join-Path $folder 'snappy.exe' }
$program = @($installed, $stopped) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if ($program) { Start-Process -FilePath $program -ArgumentList '--background' }
