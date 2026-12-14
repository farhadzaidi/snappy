# Installs a release's Windows package on a GitHub-hosted runner, checks that a new terminal
# runs the installed Snappy as `snappy`, uninstalls it with `snappy uninstall`, and checks that
# the program, its folder on the Path, and Snappy's files are gone, the Path is as it was, and
# uninstalling again finds nothing. Run by .github/workflows/install-test.yml, once for each
# package:
#
#   tools/install/smoke/windows.ps1 -Package msi|setup -Folder <folder with the release's files> [-Version <version>]
#
# The MSI installs with `msiexec /i … /qn`, the setup program with `/S`. The version is read
# from the files' names unless given. Nothing starts Snappy itself: --version and uninstall
# need no window.
#
# It installs Snappy for the runner's user and changes that user's Path, so it refuses to run
# anywhere but a GitHub-hosted runner, which is thrown away afterwards, or a test machine,
# where tools/install/smoke/machine.sh runs it with SNAPPY_TEST_MACHINE=1.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [ValidateSet('msi', 'setup')] [string] $Package,
    [Parameter(Mandatory)] [string] $Folder,
    [string] $Version = ''
)
$ErrorActionPreference = 'Stop'

$Root = Resolve-Path (Join-Path $PSScriptRoot '..\..\..')
$InstallFolder = Join-Path $env:LOCALAPPDATA 'Programs\Snappy'
$Program = Join-Path $InstallFolder 'snappy.exe'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Snappy'
# What Snappy keeps for the user, which uninstalling with --delete-settings deletes.
$SnappyFiles = @((Join-Path $env:LOCALAPPDATA 'Snappy'), (Join-Path $env:APPDATA 'Snappy'),
    (Join-Path $env:LOCALAPPDATA 'io.github.farhadzaidi.Snappy.App'), 'HKCU:\Software\Snappy', (Join-Path ([Environment]::GetFolderPath('Programs')) 'Snappy.lnk'))
# How long the uninstaller, which starts once snappy uninstall exits, may take.
$RemovalWaitSeconds = 180
# Exit codes from msiexec that mean it installed: done, and done once Windows restarts.
$InstalledCodes = @(0, 1641, 3010)

function Fail([string] $Text) {
    Write-Host "FAIL $Text"
    exit 1
}

$onRunner = $env:GITHUB_ACTIONS -eq 'true' -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted'
if (-not $onRunner -and $env:SNAPPY_TEST_MACHINE -ne '1') {
    Fail 'this installs Snappy for real, so it runs only on a GitHub-hosted runner or a test machine'
}
# A new terminal's PowerShell: PowerShell 7 where it's installed, as on the runners, else the
# Windows PowerShell every Windows has.
$Shell = if (Get-Command pwsh -ErrorAction SilentlyContinue) { 'pwsh' } else { 'powershell' }
$Temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }

$pattern = if ($Package -eq 'msi') { 'Snappy-*-windows-*.msi' } else { 'Snappy-*-windows-*-setup.exe' }
$file = Get-ChildItem -Path $Folder -Filter $pattern -Recurse | Select-Object -First 1
if (-not $file) { Fail "$Folder doesn't hold a file named $pattern" }
$named = $file.Name -replace '^Snappy-([0-9.]+)-windows-.*$', '$1'
if (-not $Version) { $Version = $named }
if ($named -ne $Version) { Fail "$($file.Name) is $named's, not $Version's" }

# The person's own Path, as a new terminal reads it from the registry.
function Get-UserPath {
    $value = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($null -eq $value) { return '' }
    return $value
}

# The Path's entries, without the empty ones a trailing or doubled ';' makes. Windows Installer
# drops those when it takes its entry back out, which changes nothing a terminal sees.
function Get-UserPathEntries {
    return @((Get-UserPath) -split ';' | Where-Object { $_ -ne '' })
}

# Runs $Command in a new PowerShell whose Path is built from the registry, as Windows builds a
# new terminal's: the system's Path, then the person's. A program the runner starts inherits
# the runner's own environment instead, which no installer changes.
function Invoke-InNewShell([string] $Command) {
    $setPath = '$env:Path = [Environment]::GetEnvironmentVariable(''Path'', ''Machine'') + '';'' + [Environment]::GetEnvironmentVariable(''Path'', ''User''); '
    $output = & $Shell -NoProfile -NonInteractive -Command ($setPath + $Command) 2>&1 | Out-String
    return [pscustomobject]@{ Output = $output.Trim(); Code = $LASTEXITCODE }
}

# The Path's entries that are Snappy's folder, with or without a closing backslash.
function Get-SnappyEntries {
    return @((Get-UserPath) -split ';' | Where-Object { $_.TrimEnd('\') -eq $InstallFolder })
}

$pathBefore = Get-UserPath
$entriesBefore = Get-UserPathEntries
Write-Host "The Path before: $pathBefore"

Write-Host "== Installing $($file.Name)"
if ($Package -eq 'msi') {
    $log = Join-Path $Temp 'snappy-msi.log'
    $process = Start-Process -FilePath msiexec.exe -ArgumentList '/i', "`"$($file.FullName)`"", '/qn', '/norestart', '/l*v', "`"$log`"" -Wait -PassThru
    if ($InstalledCodes -notcontains $process.ExitCode) {
        Get-Content -LiteralPath $log -Tail 50 -ErrorAction SilentlyContinue
        Fail "msiexec stopped with code $($process.ExitCode)"
    }
} else {
    $process = Start-Process -FilePath $file.FullName -ArgumentList '/S' -Wait -PassThru
    if ($process.ExitCode -ne 0) { Fail "the setup program stopped with code $($process.ExitCode)" }
    if (-not (Test-Path -LiteralPath $UninstallKey)) { Fail "the setup program's Settings > Apps entry is missing" }
}
if (-not (Test-Path -LiteralPath $Program)) { Fail "$Program isn't there" }
$entries = Get-SnappyEntries
if ($entries.Count -ne 1) { Fail "the Path holds Snappy's folder $($entries.Count) times: $(Get-UserPath)" }

Write-Host '== Checking snappy in a new shell'
$found = Invoke-InNewShell '(Get-Command snappy -CommandType Application | Select-Object -First 1).Source'
if ($found.Code -ne 0 -or -not $found.Output) { Fail "a new shell doesn't find snappy: $($found.Output)" }
if ($found.Output -ne $Program) { Fail "a new shell runs $($found.Output), not $Program" }
# Piped, so PowerShell waits for the program, which is a windowed one, and takes its output.
$said = Invoke-InNewShell 'snappy --version | Out-String'
if ($said.Code -ne 0) { Fail "snappy --version failed: $($said.Output)" }
if ($said.Output -ne "Snappy $Version") { Fail "snappy --version says `"$($said.Output)`", not `"Snappy $Version`"" }
Write-Host "$($found.Output): $($said.Output)"

Write-Host '== snappy uninstall --yes --delete-settings'
# Some of what Snappy keeps, as a run leaves it.
$settings = Join-Path $env:APPDATA 'Snappy\config'
$null = New-Item -ItemType Directory -Force -Path $settings, (Join-Path $env:LOCALAPPDATA 'Snappy\Logs')
Set-Content -LiteralPath (Join-Path $settings 'settings.json') -Value '{}'
$said = & $Program uninstall --yes --delete-settings | Out-String
Write-Host $said
if ($LASTEXITCODE -ne 0) { Fail "snappy uninstall stopped with code $LASTEXITCODE" }
# The package's own uninstaller removes the program once snappy uninstall has exited.
$deadline = (Get-Date).AddSeconds($RemovalWaitSeconds)
while ((Test-Path -LiteralPath $InstallFolder) -and (Get-Date) -lt $deadline) { Start-Sleep -Seconds 2 }

Write-Host '== Checking nothing is left'
if (Test-Path -LiteralPath $InstallFolder) { Fail "$InstallFolder is still there" }
if (Test-Path -LiteralPath $UninstallKey) { Fail "the Settings > Apps entry is still there" }
foreach ($path in $SnappyFiles) {
    if (Test-Path -LiteralPath $path) { Fail "$path is still there" }
}
$entries = Get-SnappyEntries
if ($entries.Count -ne 0) { Fail "the Path still holds Snappy's folder: $(Get-UserPath)" }
if (((Get-UserPathEntries) -join ';') -ne ($entriesBefore -join ';')) {
    Fail "the Path's entries aren't as they were: $(Get-UserPath)"
}
$found = Invoke-InNewShell 'Get-Command snappy -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source'
if ($found.Output) { Fail "a new shell still finds snappy: $($found.Output)" }

Write-Host '== Uninstalling again'
$said = (& $Shell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $Root 'tools\uninstall\uninstall.ps1') -Yes -DeleteSettings *>&1 | Out-String).Trim()
Write-Host $said
if ($said -ne "Snappy isn't installed.") { Fail 'the second uninstall found something' }
Write-Host "PASS $Package"
