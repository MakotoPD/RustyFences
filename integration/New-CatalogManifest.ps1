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
    description = 'Group file references, browse folders and search loaded items. RustyFences can hide grouped files on your personal desktop using the Windows Hidden attribute. Folder portals can change files when file operations are enabled. Settings and layouts stay on your computer. RustyFiles handles catalog updates. RustyFences sends no telemetry. Opening a network folder or running a user-selected script can access the network.'
    usage = 'Use the tray icon to create a fence, open Settings or enable Windows startup. Drop files onto a group to add references. Desktop settings control whether grouping hides desktop files. Removing the add-on clears its startup shortcut and restores the file visibility it changed. Your saved layouts stay in your profile.'
}
@{ addons = @($entry) } | ConvertTo-Json -Depth 8
