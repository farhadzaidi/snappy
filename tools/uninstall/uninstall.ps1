# Removes Snappy from a Windows PC, however it was installed. Published with each release, so
# people can run, in PowerShell:
#
#   irm https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.ps1 | iex
#
# With options:
#
#   & ([scriptblock]::Create((irm https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.ps1))) -DeleteSettings
#
#   -DeleteSettings   delete Snappy's settings too; they're kept otherwise
#   -Yes              answer yes to every question
#   -Force            uninstall even when hidden windows can't be brought back or
#                     something else can't be removed
#
# This finds Snappy and runs `snappy.exe uninstall`, which asks once, quits Snappy so hidden
# windows come back, undoes its changes, deletes its files, and hands the program to its
# uninstaller as it exits. This then waits for the program to be gone. Without a program to
# run, it offers to delete the files Snappy left. Nothing here needs administrator rights.
#
# Written for Windows PowerShell 5.1, which every Windows 11 has, and PowerShell 7. Everything
# runs inside one script block, so piped to iex it leaves nothing behind in the session, and
# it never calls exit, which would close the window.
& {
    [CmdletBinding()]
    param(
        [switch] $DeleteSettings,
        [switch] $Yes,
        [switch] $Force,
        # Whatever isn't an option, so a mistyped one is refused rather than ignored.
        [Parameter(ValueFromRemainingArguments)] [string[]] $Unknown
    )

    $Publisher = 'Syed F Zaidi'
    $InstallFolder = Join-Path $env:LOCALAPPDATA 'Programs\Snappy'
    # How long the uninstaller may take after Snappy exits.
    $RemovalWaitSeconds = 120

    function Write-Line([string] $Text) {
        Write-Host $Text
    }

    function Confirm-Step([string] $Question) {
        if ($Yes) { return $true }
        $answer = Read-Host "$Question [y/N]"
        return $answer -match '^[yY]'
    }

    # The installed Snappy's program: where the setup program says it put it, or else the usual
    # folder, where the .msi puts it.
    function Find-Program {
        $keys = @(
            'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
            'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
        )
        foreach ($key in $keys) {
            $entries = Get-ItemProperty -Path $key -ErrorAction SilentlyContinue |
                Where-Object {
                    $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'Snappy' -and
                    $_.PSObject.Properties['Publisher'] -and $_.Publisher -eq $Publisher -and
                    $_.PSObject.Properties['InstallLocation'] -and $_.InstallLocation
                }
            foreach ($entry in $entries) {
                $program = Join-Path $entry.InstallLocation 'snappy.exe'
                if (Test-Path -LiteralPath $program) { return $program }
            }
        }
        $program = Join-Path $InstallFolder 'snappy.exe'
        if (Test-Path -LiteralPath $program) { return $program }
        return $null
    }

    # Runs `snappy.exe uninstall` with the program at $Program and returns its exit status.
    function Invoke-Uninstall([string] $Program) {
        $arguments = @('uninstall')
        if ($DeleteSettings) { $arguments += '--delete-settings' }
        if ($Yes) { $arguments += '--yes' }
        if ($Force) { $arguments += '--force' }
        $process = Start-Process -FilePath $Program -ArgumentList $arguments -NoNewWindow -PassThru
        # Reading the handle first keeps the exit code, which Windows PowerShell otherwise loses.
        $null = $process.Handle
        $process.WaitForExit()
        return $process.ExitCode
    }

    # Waits for the uninstaller Snappy handed its program to as it exited.
    function Wait-Removal([string] $Program) {
        $deadline = (Get-Date).AddSeconds($RemovalWaitSeconds)
        while ((Test-Path -LiteralPath $Program) -and (Get-Date) -lt $deadline) {
            Start-Sleep -Milliseconds 500
        }
        return -not (Test-Path -LiteralPath $Program)
    }

    # Without Snappy's program to run, offers to delete the files it left: everything but the
    # settings, unless asked to delete those too.
    function Invoke-LeftoverCleanup {
        $settingsFolder = Join-Path $env:APPDATA 'Snappy'
        $found = @(
            (Join-Path $env:LOCALAPPDATA 'Snappy'),
            (Join-Path $env:LOCALAPPDATA 'io.github.farhadzaidi.Snappy.App')
        ) | Where-Object { Test-Path -LiteralPath $_ }
        $settings = Join-Path $settingsFolder 'config\settings.json'
        if ($DeleteSettings -and (Test-Path -LiteralPath $settingsFolder)) {
            $found = @($found) + $settingsFolder
        }
        if (-not $found) {
            if (Test-Path -LiteralPath $settings) {
                Write-Line "Your settings are still in $settingsFolder. Add -DeleteSettings to delete them."
            }
            return
        }
        Write-Line "Snappy's files are still here:"
        $found | ForEach-Object { Write-Line "  $_" }
        if (Confirm-Step 'Delete them?') {
            $found | ForEach-Object { Remove-Item -LiteralPath $_ -Recurse -Force }
            Write-Line 'Deleted them.'
        }
    }

    if ($Unknown) {
        Write-Line "$($Unknown[0]) isn't an option. Use -DeleteSettings, -Yes, -Force, or none."
        return
    }
    $program = Find-Program
    if (-not $program) {
        Write-Line "Snappy isn't installed."
        Invoke-LeftoverCleanup
        return
    }
    $status = Invoke-Uninstall $program
    if ($status -eq 0) {
        if (Wait-Removal $program) {
            Write-Line 'Done.'
        } else {
            Write-Line "Snappy's program is still there. Uninstall it in Settings > Apps > Installed apps."
        }
    }
} @args
