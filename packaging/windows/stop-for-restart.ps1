# Run by the MSI before it replaces a running Snappy: stops it for a restart, so windows hidden
# in other workspaces stay hidden, and leaves a mark for start-after-restart.ps1 to start it
# again. tools/release/windows.ps1 passes this to the package encoded, since Windows Installer
# would read its brackets as properties.
$session = (Get-Process -Id $PID).SessionId
$running = @(Get-Process -Name snappy -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session })
if (-not $running) { exit 0 }
try {
    $event = [System.Threading.EventWaitHandle]::OpenExisting('Local\Snappy.Restart')
} catch {
    # A Snappy that doesn't listen for it; the package's CloseApplication quits it instead.
    exit 0
}
$null = $event.Set()
$running | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
$null = New-Item -ItemType File -Force -Path (Join-Path $env:TEMP 'snappy-restart')
