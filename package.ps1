[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath $PSScriptRoot
try {
    cargo build --locked --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'RustyFences build failed.' }

    $manifest = Get-Content -LiteralPath Cargo.toml -Raw
    $version = [regex]::Match($manifest, '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
    if (!$version) { throw 'Cargo.toml does not contain a package version.' }

    $directory = New-Item -ItemType Directory -Path dist -Force
    $zip = Join-Path $directory.FullName "rustyfences-$version-x64.zip"
    $exe = Join-Path $PSScriptRoot 'target\x86_64-pc-windows-msvc\release\rustyfences.exe'
    $notices = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'integration') -File -Filter '*.txt' |
        ForEach-Object FullName
    Compress-Archive -LiteralPath (@($exe) + @($notices)) -DestinationPath $zip -Force
    [pscustomobject]@{
        path = $zip
        sha256 = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        size = (Get-Item -LiteralPath $zip).Length
    } | ConvertTo-Json
}
finally {
    Pop-Location
}
