# Installs Snappy on a Windows PC, or updates it to the latest release. Published with each
# release, so people can run, in PowerShell:
#
#   irm https://github.com/farhadzaidi/snappy/releases/latest/download/install.ps1 | iex
#
# With options:
#
#   & ([scriptblock]::Create((irm https://github.com/farhadzaidi/snappy/releases/latest/download/install.ps1))) -Msi
#
#   -Msi      install the Windows Installer package instead of running the setup program
#   -NoOpen   don't open Snappy afterwards
#
# This downloads the latest release's setup program for this PC into a temporary folder,
# checks it against the release's SHA256SUMS, and runs it without its pages, for the current
# user only, with no administrator rights, which puts the snappy command on the Path. Run
# again, it updates Snappy with the same kind of installer it was installed with, or says it's
# up to date. Then it opens Snappy.
#
# Written for Windows PowerShell 5.1, which every Windows 11 has, and PowerShell 7. Everything
# runs inside one script block, so piped to iex it leaves nothing behind in the session, and
# it never calls exit, which would close the window.
& {
    [CmdletBinding()]
    param(
        [switch] $Msi,
        [switch] $NoOpen,
        # Whatever isn't an option, so a mistyped one is refused rather than ignored.
        [Parameter(ValueFromRemainingArguments)] [string[]] $Unknown
    )
    $ErrorActionPreference = 'Stop'
    # Windows PowerShell's progress bar slows downloads down many times over.
    $ProgressPreference = 'SilentlyContinue'

    $Releases = 'https://github.com/farhadzaidi/snappy/releases'
    $Publisher = 'Syed F Zaidi'
    $InstallFolder = Join-Path $env:LOCALAPPDATA 'Programs\Snappy'
    # Windows 11's first build.
    $MinimumBuild = 22000
    # Exit codes from msiexec that mean it installed: done, and done once Windows restarts.
    $InstalledCodes = @(0, 1641, 3010)
    # The file in %TEMP% the .msi's stop-for-restart.ps1 leaves for it to start Snappy again.
    $RestartMark = 'snappy-restart'

    function Write-Line([string] $Text) {
        Write-Host $Text
    }

    # The installed Snappy: its version, its folder, and whether it came from the .msi.
    function Find-Installed {
        $keys = @(
            'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
            'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
        )
        foreach ($key in $keys) {
            $entries = Get-ItemProperty -Path $key -ErrorAction SilentlyContinue |
                Where-Object {
                    $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'Snappy' -and
                    $_.PSObject.Properties['Publisher'] -and $_.Publisher -eq $Publisher
                }
            foreach ($entry in $entries) {
                $folder = $InstallFolder
                if ($entry.PSObject.Properties['InstallLocation'] -and $entry.InstallLocation) {
                    $folder = $entry.InstallLocation
                }
                # The .msi lists Snappy under HKLM even when it installed for one user, so an entry
                # counts only where its program is.
                if (-not (Test-Path -LiteralPath (Join-Path $folder 'snappy.exe'))) { continue }
                return [pscustomobject]@{
                    Version = [string] $entry.DisplayVersion
                    Folder  = $folder
                    FromMsi = [bool] ($entry.PSObject.Properties['WindowsInstaller'] -and $entry.WindowsInstaller -eq 1)
                }
            }
        }
        return $null
    }

    # The Snappy daemons running in this session.
    function Get-RunningSnappy {
        $session = (Get-Process -Id $PID).SessionId
        return @(Get-Process -Name snappy -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session })
    }

    # Either installer stops a running Snappy for a restart and starts it again only once it has
    # installed, so after a failed install this starts the copy still in place, without its
    # window, and drops the mark the .msi's stop-for-restart.ps1 left for a restart that won't
    # come.
    function Resume-StoppedSnappy([bool] $WasRunning, [string] $Program) {
        if (-not $WasRunning -or @(Get-RunningSnappy).Count -gt 0) { return }
        Remove-Item -LiteralPath (Join-Path $env:TEMP $RestartMark) -Force -ErrorAction SilentlyContinue
        if (Test-Path -LiteralPath $Program) {
            Start-Process -FilePath $Program -ArgumentList '--background'
        }
    }

    # Runs a program, waits for it, and returns its exit code.
    function Invoke-Program([string] $Program, [string[]] $Arguments) {
        $process = Start-Process -FilePath $Program -ArgumentList $Arguments -PassThru
        # Reading the handle first keeps the exit code, which Windows PowerShell otherwise loses.
        $null = $process.Handle
        $process.WaitForExit()
        return $process.ExitCode
    }

    $work = $null
    try {
        if ($Unknown) { throw "$($Unknown[0]) isn't an option. Use -Msi, -NoOpen, or neither." }
        if ([Environment]::OSVersion.Version.Build -lt $MinimumBuild) {
            throw 'Snappy needs Windows 11.'
        }
        # The PC's own architecture, which an emulated PowerShell doesn't report.
        $native = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE
        $arch = switch ($native) {
            'AMD64' { 'x64' }
            'ARM64' { 'arm64' }
            default { throw "Snappy runs on x64 and Arm64 PCs, and this one is $native." }
        }

        $work = Join-Path ([IO.Path]::GetTempPath()) ('snappy-install-' + [Guid]::NewGuid().ToString('N'))
        $null = New-Item -ItemType Directory -Path $work

        Write-Line 'Finding the latest release...'
        $sums = Join-Path $work 'SHA256SUMS'
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$Releases/latest/download/SHA256SUMS" -OutFile $sums
        } catch {
            throw "Couldn't reach GitHub to find the latest release. Check your connection and try again."
        }
        # Every release holds the macOS package, whose name carries the version.
        $version = Get-Content -LiteralPath $sums |
            ForEach-Object { if ($_ -match '^[0-9a-fA-F]{64} [ *]Snappy-([0-9.]+)-macos-universal\.pkg$') { $Matches[1] } } |
            Select-Object -First 1
        if (-not $version) { throw "The latest release doesn't list Snappy's files. Try again later." }
        Write-Line "The latest release is Snappy $version."

        $installed = Find-Installed
        if ($installed -and $installed.Version) {
            if ($installed.Version -eq $version) {
                Write-Line "Snappy $version is already installed, the latest release."
                return
            }
            if ([version] $installed.Version -gt [version] $version) {
                Write-Line "Snappy $($installed.Version) is installed, which is newer than the latest release, $version."
                return
            }
        }
        # The two kinds of installer don't know about each other, so an update uses the one
        # that installed Snappy.
        $useMsi = [bool] $Msi
        if ($installed) {
            if ($Msi -and -not $installed.FromMsi) {
                throw 'Snappy is installed with the setup program. Run this without -Msi to update it, or uninstall Snappy first.'
            }
            $useMsi = $installed.FromMsi
        }

        $file = if ($useMsi) { "Snappy-$version-windows-$arch.msi" } else { "Snappy-$version-windows-$arch-setup.exe" }
        $path = Join-Path $work $file
        Write-Line "Downloading $file..."
        try {
            Invoke-WebRequest -UseBasicParsing -Uri "$Releases/download/v$version/$file" -OutFile $path
        } catch {
            throw "Couldn't download $file. Check your connection and try again."
        }
        $expected = Get-Content -LiteralPath $sums |
            ForEach-Object { $fields = $_ -split '\s+', 2; if ($fields.Count -eq 2 -and $fields[1].TrimStart('*') -eq $file) { $fields[0] } } |
            Select-Object -First 1
        $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        if (-not $expected -or $expected -ne $actual) {
            throw "$file doesn't match the release's SHA256SUMS, so it wasn't installed. Try again later."
        }

        # Either installer stops a running Snappy for a restart and starts it again itself.
        $wasRunning = @(Get-RunningSnappy).Count -gt 0
        $oldProgram = if ($installed) { Join-Path $installed.Folder 'snappy.exe' } else { Join-Path $InstallFolder 'snappy.exe' }
        Write-Line 'Installing Snappy...'
        if ($useMsi) {
            $code = Invoke-Program 'msiexec.exe' @('/i', "`"$path`"", '/passive', '/norestart')
            if ($InstalledCodes -notcontains $code) {
                Resume-StoppedSnappy $wasRunning $oldProgram
                throw "Snappy wasn't installed. The installer stopped with code $code."
            }
        } else {
            $code = Invoke-Program $path @('/S')
            if ($code -ne 0) {
                Resume-StoppedSnappy $wasRunning $oldProgram
                throw "Snappy wasn't installed. The setup program stopped with code $code."
            }
        }

        $now = Find-Installed
        $program = if ($now) { Join-Path $now.Folder 'snappy.exe' } else { Join-Path $InstallFolder 'snappy.exe' }
        if (-not (Test-Path -LiteralPath $program)) { throw "Snappy wasn't installed. Its program isn't in $(Split-Path $program)." }
        if ($installed -and $installed.Version) {
            Write-Line "Updated Snappy from $($installed.Version) to $version."
        } else {
            Write-Line "Installed Snappy $version."
        }
        # Both installers put Snappy's folder on the Path, which only terminals opened from now
        # on read.
        Write-Line 'To use snappy in a terminal, open a new one.'
        if (-not $NoOpen) {
            Write-Line 'Opening Snappy...'
            Start-Process -FilePath $program
        }
    } catch {
        Write-Line $_.Exception.Message
    } finally {
        if ($work -and (Test-Path -LiteralPath $work)) {
            Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
} @args
