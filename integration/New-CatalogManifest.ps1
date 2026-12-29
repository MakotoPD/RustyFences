[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string[]]$Packages
)

$ErrorActionPreference = 'Stop'
$repository = 'https://github.com/MakotoPD/RustyFences'
$version = $null
$files = [ordered]@{}
foreach ($path in $Packages) {
    $package = Get-Item -LiteralPath $path
    $name = [regex]::Match($package.Name, '^rustyfences-(?<version>\d+\.\d+\.\d+)-(?<arch>x64|arm64)\.zip$')
    if (!$name.Success -or $package.PSIsContainer -or $package.Length -le 0) {
        throw "Expected a RustyFences release ZIP at $path."
    }
    $packageVersion = $name.Groups['version'].Value
    $architecture = $name.Groups['arch'].Value
    if (($version -and $version -ne $packageVersion) -or $files.Contains($architecture)) {
        throw 'Pass one ZIP per architecture, all from the same version.'
    }
    $version = $packageVersion
    $archive = [IO.Compression.ZipFile]::OpenRead($package.FullName)
    try {
        $program = $archive.GetEntry('rustyfences.exe')
        if (!$program -or $program.Length -le 0) { throw "$path is missing its root executable." }
    }
    finally { $archive.Dispose() }
    $files[$architecture] = [ordered]@{
        url = "$repository/releases/download/v$version/$($package.Name)"
        sha256 = (Get-FileHash -LiteralPath $package.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        size = $package.Length
    }
}

$entry = [ordered]@{
    id = 'rustyfences'
    name = 'RustyFences'
    version = $version
    by = 'community'
    author = 'MakotoPD'
    license = 'AGPL-3.0-only'
    experimental = $true
    source = $repository
    files = $files
    uninstall = '--uninstall'
    icon = "$repository/releases/download/v$version/rustyfences.png"
    screenshots = @(
        "https://raw.githubusercontent.com/MakotoPD/RustyFences/v$version/assets/showcase/liquid-glass-dark.png",
        "https://raw.githubusercontent.com/MakotoPD/RustyFences/v$version/assets/showcase/liquid-glass-light.png"
    )
    summary = 'Organize your Windows desktop with tabbed fences and live folder views.'
    description = 'Group file references, browse folders, run local searches and arrange fences on the RustyFiles desktop. Layouts are stored on your computer. RustyFences does not send telemetry. Opening a network folder or running a user-selected script can access the network.'
    usage = 'Open RustyFences from its tray icon to create a fence or change its settings. Drop files onto a group to add references. The desktop context menu command is also available on hosts with the RustyFences integration.'
}
@{ addons = @($entry) } | ConvertTo-Json -Depth 8
