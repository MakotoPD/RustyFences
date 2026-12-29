[CmdletBinding()]
param(
    [ValidateSet('x64', 'arm64')]
    [string]$Architecture = 'x64'
)

$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    $target = switch ($Architecture) {
        'x64' { 'x86_64-pc-windows-msvc' }
        'arm64' { 'aarch64-pc-windows-msvc' }
    }
    cargo build --locked --release --target $target
    if ($LASTEXITCODE -ne 0) { throw 'RustyFences build failed.' }

    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not read the Cargo package metadata.' }
    $version = ($metadata.packages | Where-Object name -eq 'rustyfences').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'A plain RustyFences package version is required.' }

    $directory = New-Item -ItemType Directory -Path dist -Force
    $zip = Join-Path $directory.FullName "rustyfences-$version-$Architecture.zip"
    $update = Join-Path $directory.FullName "rustyfences-$version-$Architecture-update.exe"
    $exe = Join-Path $metadata.target_directory "$target\release\rustyfences.exe"
    $portable = Join-Path $PSScriptRoot 'integration\rustyfences-portable.json'
    $license = Join-Path $PSScriptRoot 'LICENSE'
    $notices = Join-Path $directory.FullName 'THIRD-PARTY-NOTICES.txt'
    $noticeFiles = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'integration') -File -Filter '*.txt' |
        Sort-Object Name
    $sections = foreach ($notice in $noticeFiles) {
        "$($notice.BaseName)`n`n$([IO.File]::ReadAllText($notice.FullName).TrimEnd())"
    }
    [IO.File]::WriteAllText($notices, ($sections -join "`n`n") + "`n")
    Compress-Archive -LiteralPath @($exe, $portable, $license, $notices) -DestinationPath $zip -Force
    Copy-Item -LiteralPath $exe -Destination $update -Force
    [pscustomobject]@{
        path = $zip
        architecture = $Architecture
        version = $version
        sha256 = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        size = (Get-Item -LiteralPath $zip).Length
        updatePath = $update
        updateSha256 = (Get-FileHash -LiteralPath $update -Algorithm SHA256).Hash.ToLowerInvariant()
        updateSize = (Get-Item -LiteralPath $update).Length
    } | ConvertTo-Json
}
finally {
    Pop-Location
}
