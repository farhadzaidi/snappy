# Removes Snappy from a Windows PC, however it was installed. Published with each release, so
# people can run, in PowerShell:
#
#   irm https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.ps1 | iex
#
# With options:
#
#   & ([scriptblock]::Create((irm https://github.com/farhadzaidi/snappy/releases/latest/download/uninstall.ps1))) -KeepSettings
#
#   -KeepSettings   keep Snappy's settings file, for installing it again later
#   -Yes            answer yes to every question
#
# First Snappy undoes its own changes with `snappy.exe --uninstall`: it quits so hidden windows
# come back, turns off Open at login, and deletes its files. Then this removes the program the
# way it was installed: the .msi, which winget uses too, or the -setup.exe. It asks once before
# changing anything. Nothing here needs administrator rights. Written for Windows PowerShell 5.1, which every Windows 11 has.
param(
    [switch] $KeepSettings,
    [switch] $Yes
)

$Publisher = 'Syed F Zaidi'
$InstallFolder = Join-Path $env:LOCALAPPDATA 'Programs\Snappy'

function Write-Line([string] $Text) {
    Write-Host $Text
}

function Confirm-Step([string] $Question) {
    if ($Yes) { return $true }
    $answer = Read-Host "$Question [y/N]"
    return $answer -match '^[yY]'
}

# The entries Snappy's installers add under Settings > Apps.
function Get-UninstallEntry {
    $keys = @(
        'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
    )
    foreach ($key in $keys) {
        Get-ItemProperty -Path $key -ErrorAction SilentlyContinue |
            Where-Object {
                $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'Snappy' -and
                $_.PSObject.Properties['Publisher'] -and $_.Publisher -eq $Publisher
            }
    }
}

# Runs Snappy's own cleanup with the program at $Program and returns its exit status.
function Invoke-Cleanup([string] $Program) {
    $arguments = @('--uninstall')
    if ($KeepSettings) { $arguments += '--keep-settings' }
    # Snappy then leaves removing the program to this script.
    $env:SNAPPY_UNINSTALL_SCRIPT = '1'
    $process = Start-Process -FilePath $Program -ArgumentList $arguments -NoNewWindow -PassThru
    # Reading the handle first keeps the exit code, which Windows PowerShell otherwise loses.
    $null = $process.Handle
    $process.WaitForExit()
    # `irm | iex` runs this in the person's own session; don't leave the variable there.
    Remove-Item Env:SNAPPY_UNINSTALL_SCRIPT -ErrorAction SilentlyContinue
    return $process.ExitCode
}

# Without Snappy's program to run, offers to delete the folders it keeps its files in.
function Invoke-LeftoverCleanup {
    if ($KeepSettings) { return }
    $found = @(
        (Join-Path $env:APPDATA 'Snappy'),
        (Join-Path $env:LOCALAPPDATA 'Snappy'),
        (Join-Path $env:LOCALAPPDATA 'io.github.farhadzaidi.Snappy.App')
    ) | Where-Object { Test-Path -LiteralPath $_ }
    if (-not $found) { return }
    Write-Line "Snappy's files are still here:"
    $found | ForEach-Object { Write-Line "  $_" }
    if (Confirm-Step 'Delete them?') {
        $found | ForEach-Object { Remove-Item -LiteralPath $_ -Recurse -Force }
        Write-Line 'Deleted them.'
    }
}

function Uninstall-Snappy {
    $entries = @(Get-UninstallEntry)
    $program = Join-Path $InstallFolder 'snappy.exe'
    $hasProgram = Test-Path -LiteralPath $program

    if (-not $entries -and -not $hasProgram) {
        Write-Line "Snappy isn't installed."
        Invoke-LeftoverCleanup
        return $true
    }

    $question = 'Remove Snappy and its settings from this computer?'
    if ($KeepSettings) { $question = 'Remove Snappy from this computer, keeping its settings?' }
    if (-not (Confirm-Step $question)) {
        Write-Line 'Nothing was changed.'
        return $false
    }

    if ($hasProgram) {
        Write-Line "Removing Snappy's changes and files..."
        $status = Invoke-Cleanup $program
        if ($status -ne 0) {
            if ($status -eq 2) { Write-Line 'This copy of Snappy is too old to undo its own changes.' }
            if (-not (Confirm-Step "Remove Snappy's program anyway?")) { return $false }
        }
    }

    $removed = $true
    foreach ($entry in $entries) {
        if ($entry.PSChildName -match '^\{[0-9A-Fa-f-]+\}$') {
            Write-Line 'Removing Snappy with Windows Installer...'
            $process = Start-Process -FilePath msiexec.exe -ArgumentList @('/x', $entry.PSChildName, '/passive', '/norestart') -Wait -PassThru
            # 1605: it was already gone.
            if ($process.ExitCode -notin @(0, 1605)) {
                Write-Line "Windows Installer couldn't remove Snappy. Uninstall it in Settings > Apps > Installed apps."
                $removed = $false
            }
        } elseif ($entry.PSObject.Properties['UninstallString']) {
            Write-Line 'Removing Snappy with its uninstaller...'
            $folder = $entry.InstallLocation
            $uninstaller = Join-Path $folder 'uninstall.exe'
            # `_?=` runs the uninstaller in place, so waiting for it waits for the removal.
            $process = Start-Process -FilePath $uninstaller -ArgumentList @('/S', "_?=$folder") -Wait -PassThru
            if ($process.ExitCode -ne 0) {
                Write-Line "Snappy's uninstaller didn't finish. Uninstall it in Settings > Apps > Installed apps."
                $removed = $false
            } else {
                # Run in place, the uninstaller leaves itself and its folder behind.
                Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
    }
    if (-not $entries -and (Test-Path -LiteralPath $InstallFolder)) {
        Remove-Item -LiteralPath $InstallFolder -Recurse -Force
        Write-Line "Deleted $InstallFolder."
    }

    return $removed
}

if (Uninstall-Snappy) {
    Write-Line 'Done.'
} else {
    Write-Line "Snappy isn't completely removed."
}
