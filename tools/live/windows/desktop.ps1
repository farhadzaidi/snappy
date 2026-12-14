# Runs a .cmd script in the desktop session of the user running this, from a session that has
# none (SSH), and waits until it ends. A one-time scheduled task with the user's interactive
# token carries it there. It goes through the Task Scheduler's COM interface, because a
# standard user's SSH session can't reach the ScheduledTasks cmdlets. Exits with the script's
# exit code, or 124 when it didn't end in time.
#
#   .\desktop.ps1 -Script C:\Users\me\live\task.cmd -Seconds 600
param(
    [Parameter(Mandatory)][string]$Script,
    [int]$Seconds = 600
)
$ErrorActionPreference = 'Stop'

$taskAction = 0                # TASK_ACTION_EXEC
$interactiveToken = 3          # TASK_LOGON_INTERACTIVE_TOKEN: the user's desktop session
$createOrUpdate = 6
$notYetRun = 0x41303           # SCHED_S_TASK_HAS_NOT_RUN
$running = 4                   # TASK_STATE_RUNNING

$scheduler = New-Object -ComObject Schedule.Service
$scheduler.Connect()
$folder = $scheduler.GetFolder('\')
$definition = $scheduler.NewTask(0)
$definition.Principal.LogonType = $interactiveToken
$definition.Settings.ExecutionTimeLimit = "PT$($Seconds)S"
$definition.Settings.DisallowStartIfOnBatteries = $false
$action = $definition.Actions.Create($taskAction)
$action.Path = "$env:SystemRoot\System32\cmd.exe"
$action.Arguments = "/c `"$Script`""
$action.WorkingDirectory = Split-Path $Script

$name = "snappy-desktop-$([guid]::NewGuid())"
$task = $folder.RegisterTaskDefinition($name, $definition, $createOrUpdate, $null, $null, $interactiveToken)
$code = 0
try {
    $task.Run($null) | Out-Null
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ($folder.GetTask($name).LastTaskResult -eq $notYetRun -or $folder.GetTask($name).State -eq $running) {
        if ((Get-Date) -gt $deadline) {
            $folder.GetTask($name).Stop(0)
            $code = 124
            break
        }
        Start-Sleep -Milliseconds 500
    }
    if ($code -eq 0) { $code = $folder.GetTask($name).LastTaskResult }
}
finally {
    $folder.DeleteTask($name, 0)
}
exit $code
