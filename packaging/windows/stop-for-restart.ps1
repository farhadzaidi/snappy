# Run by the MSI before it replaces a running Snappy: stops it for a restart, so windows hidden
# in other workspaces stay hidden, and leaves a mark naming its program for
# start-after-restart.ps1 to start again. The release workflow passes this to the package
# encoded, since Windows Installer would read its brackets as properties, so it takes nothing
# from the package; what it shares with the other script and the installers is checked by
# apps/snappy/tests/windows_installers.rs.
$RestartMark = Join-Path $env:TEMP 'snappy-restart'
# How long Snappy gets to stop, as the setup program and snappy uninstall allow.
$StopWaitSeconds = 30
# A mark left by an install that never finished would start Snappy unasked.
Remove-Item -LiteralPath $RestartMark -Force -ErrorAction SilentlyContinue
$session = (Get-Process -Id $PID).SessionId
$running = @(Get-Process -Name snappy -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session })
if (-not $running) { exit 0 }
try {
    $event = [System.Threading.EventWaitHandle]::OpenExisting('Local\Snappy.Restart')
} catch {
    # A Snappy that doesn't listen for it; the package's CloseApplication quits it instead.
    exit 0
}
$program = [string] $running[0].Path
$null = $event.Set()
$running | Wait-Process -Timeout $StopWaitSeconds -ErrorAction SilentlyContinue
Set-Content -LiteralPath $RestartMark -Value $program
