[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('^v\d+\.\d+\.\d+$')]
    [string]$Tag
)

$ErrorActionPreference = 'Stop'
$notes = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../release.txt') -Raw -Encoding utf8
$headers = [regex]::Matches($notes, '(?m)^## Changes \((?<tag>v\d+\.\d+\.\d+)\)[ \t]*\r?$')
$found = @($headers | Where-Object { $_.Groups['tag'].Value -ceq $Tag })
if ($found.Count -ne 1) {
    throw "Add exactly one '## Changes ($Tag)' section to release.txt."
}
$start = $found[0].Index + $found[0].Length
$next = $headers | Where-Object { $_.Index -gt $start } | Select-Object -First 1
$end = if ($next) { $next.Index } else { $notes.Length }
$changes = $notes.Substring($start, $end - $start).Trim()
if (!$changes) {
    throw "The $Tag changelog section is empty."
}
$version = $Tag.Substring(1)
$downloads = "https://github.com/MakotoPD/RustyFences/releases/download/$Tag"
@"
## Downloads

- [Windows x64]($downloads/rustyfences-$version-x64.zip)
- [Windows ARM64]($downloads/rustyfences-$version-arm64.zip)

## Changes ($Tag)

$changes
"@
