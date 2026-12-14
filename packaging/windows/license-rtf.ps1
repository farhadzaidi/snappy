# Writes LICENSE, the GNU GPL, as RTF for the license pages of the MSI and the setup program.
# The release's Windows builds run it before packaging, so the pages can't drift from LICENSE:
#
#   ./packaging/windows/license-rtf.ps1 target/installer/License.rtf
#
# WiX's license box takes only RTF. Both boxes are narrower than LICENSE's lines, so each
# paragraph's lines are joined for the box to wrap. Blocks indented on every line, such as the
# copyright line and the sample notices, keep their lines; centered lines are headings.
param(
    [Parameter(Mandatory = $true)]
    [string] $Output
)
$ErrorActionPreference = 'Stop'

$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
# Indented this far, a line is centered: the title and the headings between parts.
$CenteredIndent = 8
# The left indent of list items and kept blocks, in twips: a quarter of an inch.
$BlockIndent = 360
# Space after each paragraph, in twips.
$ParagraphSpace = 120
# Half-points: 8 points, the installers' own font size.
$FontSize = 16
$ListItem = '^\s+[a-z]\) '
$Section = '^\s*\d+\. '

function ConvertTo-RtfText([string] $text) {
    $escaped = [System.Text.StringBuilder]::new()
    foreach ($character in $text.ToCharArray()) {
        $code = [int] $character
        if ($character -eq '\' -or $character -eq '{' -or $character -eq '}') {
            [void] $escaped.Append('\').Append($character)
        } elseif ($code -gt 127) {
            # RTF's \u takes a signed 16-bit number, then a fallback character for old readers.
            if ($code -gt 32767) { $code -= 65536 }
            [void] $escaped.Append("\u$code?")
        } else {
            [void] $escaped.Append($character)
        }
    }
    $escaped.ToString()
}

function Get-Indent([string] $line) {
    $line.Length - $line.TrimStart().Length
}

$text = Get-Content -Raw -LiteralPath (Join-Path $Root 'LICENSE')
$blocks = [System.Collections.Generic.List[string[]]]::new()
$block = [System.Collections.Generic.List[string]]::new()
foreach ($line in ($text -split '\r?\n')) {
    if ($line.Trim()) {
        $block.Add($line.TrimEnd())
    } elseif ($block.Count) {
        $blocks.Add($block.ToArray())
        $block.Clear()
    }
}
if ($block.Count) { $blocks.Add($block.ToArray()) }

$rtf = [System.Text.StringBuilder]::new()
[void] $rtf.Append('{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fswiss\fcharset0 Tahoma;}}')
[void] $rtf.Append("\uc1\f0\fs$FontSize`r`n")
foreach ($lines in $blocks) {
    $centered = (Get-Indent $lines[0]) -ge $CenteredIndent
    $kept = -not $centered -and $lines.Count -gt 1 -and -not ($lines[0] -match $ListItem) -and
        -not ($lines | Where-Object { (Get-Indent $_) -eq 0 })
    $heading = $centered -or ($lines.Count -eq 1 -and $lines[0] -match $Section)

    $format = "\pard\sa$ParagraphSpace"
    if ($centered) {
        $format += '\qc'
    } elseif ($kept -or $lines[0] -match $ListItem) {
        $format += "\li$BlockIndent"
    }
    $separator = if ($centered -or $kept) { '\line ' } else { ' ' }
    $body = ($lines | ForEach-Object { ConvertTo-RtfText $_.Trim() }) -join $separator
    if ($heading) { $body = "\b $body\b0" }
    [void] $rtf.Append("$format $body\par`r`n")
}
[void] $rtf.Append('}')

# .NET resolves a relative path against the process's folder, which may not be PowerShell's.
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
$folder = Split-Path -Parent $Output
if ($folder) { New-Item -ItemType Directory -Force -Path $folder | Out-Null }
[System.IO.File]::WriteAllText($Output, $rtf.ToString(), [System.Text.Encoding]::ASCII)
