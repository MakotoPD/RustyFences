# Test the RustyFiles desktop menu

The patch targets RustyFiles revision `4954e13e36f225ff53e177824320cee0c21837e3`. It uses the built-in add-on launcher, which passes the `look.json` path, language, and theme to RustyFences. The patch also exports menu material, menu density, item density, and animation preferences in that file. [RustyFiles license](RustyFiles-LICENSE.txt)

The add-on embeds matching language catalogs from `locales/`. Shared terms use the host's MIT-licensed translations where applicable. Add-on-specific labels can be corrected in the corresponding catalog. US English is the source language and fallback.

The explicit **Start with Windows** tray switch creates a shortcut in the current user's Startup folder. Its profile launcher reads the catalog's `installed.json` at sign-in to open the current add-on version. The tray switch and `--uninstall` remove that shortcut and its profile launcher. [RustyFiles add-on requirements](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)

## Catalog package

The Windows workflow tests x64 and ARM64. A push to main or a manual run attaches test ZIPs and standalone update executables as artifacts. A version-tag push publishes the packages and icon after both jobs pass. The release includes the matching section from `release.txt` as release notes and `CHANGELOG.md`, plus `addons.json` generated from the packaged ZIPs. Each ZIP contains `rustyfences.exe` at its root.

Generate a catalog manifest from the release ZIPs so the checksums and byte sizes come from the actual files.

```powershell
& .\integration\New-CatalogManifest.ps1 -Packages @(
    'dist/rustyfences-0.1.0-x64.zip'
    'dist/rustyfences-0.1.0-arm64.zip'
) | Set-Content -Encoding utf8 -LiteralPath dist/addons.json
```

The manifest declares `AGPL-3.0-only` and uses the RustyFiles catalog's `addons` wrapper. Pass it as `RUSTYFILES_ADDONS_MANIFEST` in a scratch host profile after the asset URLs are available. [RustyFiles add-on requirements](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)

`--uninstall` asks the existing process for that profile to exit after pending file operations complete. It waits for the process so the host can remove the version directory. The settings file and the contents of all fences and portals are preserved.

### Publish a release and submit it to RustyFiles

1. Choose a plain version such as `0.1.0` in `Cargo.toml`, and write its changes in `release.txt` under `## Changes (v0.1.0)`. Run `cargo check` to update `Cargo.lock` if the version changed.
2. Push the approved version tag to the public RustyFences repository. For `0.1.0`, use `git tag v0.1.0` followed by `git push origin v0.1.0`. Wait for both Windows builds and the GitHub Actions release job.
3. Use the released `addons.json` with `RUSTYFILES_ADDONS_MANIFEST` in an isolated RustyFiles profile and start RustyFiles with `--settings=addons`. Check **Install**, **Open** twice, direct launch, a live `look.json` change, and **Remove** while RustyFences is running. Verify that removal clears the optional startup shortcut and restores any file attributes changed by RustyFences. Repeat removal after a clean install. For updates, also test upgrading from the previous listed version.
4. In a fork of RustyFiles, update only the RustyFences entry in the root `addons.json`. Take the new version, package URLs, SHA-256 hashes, and byte counts from the release's `addons.json`. Run `.\scripts\cargo-guard.cmd test -p rf-app --lib addons` in the RustyFiles repository. Open a pull request such as **RustyFences in the add-on list is 0.1.1** with links to the source tag, public CI, release, and license. Describe the upgrade check and link the VirusTotal reports for both ZIPs. [RustyFiles add-on requirements](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md#updates-and-removal)

RustyFiles discovers the update after the new version appears in its catalog. Users can update from Add-ons or turn on **Update add-ons automatically** in RustyFiles.

### Standalone release updates

The workflow publishes both architecture-specific ZIPs and the corresponding `rustyfences-<version>-<arch>-update.exe` assets. The updater uses the release asset's size and SHA-256 digest from the GitHub API.

Only standalone packages carrying the portable marker opt in to these checks. Installations under the RustyFiles catalog's version directories continue to use host-managed updates.

## Test the patched host

On a Windows test profile, open PowerShell in the RustyFences repository. Build the add-on and set up an isolated RustyFiles profile.

```powershell
cargo build --locked --release
$patch = (Resolve-Path .\integration\rustyfiles-create-fence.patch).Path
$exe = (Resolve-Path .\target\release\rustyfences.exe).Path
$env:RUSTYFILES_CONFIG_DIR = Join-Path ([IO.Path]::GetTempPath()) "RustyFences-$([guid]::NewGuid())"
$env:RUSTYFILES_MULTI_INSTANCE = '1'
$env:RUSTYFILES_DESKTOP_DIR = Join-Path $env:RUSTYFILES_CONFIG_DIR 'scratch-desktop'
New-Item -ItemType Directory -Path $env:RUSTYFILES_DESKTOP_DIR -Force | Out-Null
$addon = Join-Path $env:RUSTYFILES_CONFIG_DIR 'addons\rustyfences'
New-Item -ItemType Directory -Path (Join-Path $addon '0.1.0') -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $addon '0.1.0\rustyfences.exe')
'{"version":"0.1.0","exe":"rustyfences.exe"}' |
    Set-Content -LiteralPath (Join-Path $addon 'installed.json') -Encoding utf8NoBOM
```

In a separate RustyFiles clone, check out the target revision, apply the patch, and run RustyFiles. Use Rust 1.100.1 or later for the RustyFiles checkout.

```powershell
git checkout --detach 4954e13e36f225ff53e177824320cee0c21837e3
git apply --check $patch
git apply $patch
cargo +1.100.1 run --locked -p rf-app --bin rustyfiles -- --desktop-preview
```

Right-click an empty area of the scratch desktop preview, choose **Create fence**, and check that the fence appears above the preview at the initial right-click position. To repeat the check with the classic menu, set `always_classic = true` in the `[menu]` section of the test profile's `settings.toml` and restart the preview. The command should be absent in a profile without the add-on's `installed.json`. The tray menu and `--draw-fence` also work with the public RustyFiles release.

With the add-on running, double-click an empty area in the scratch desktop to hide the fences and double-click again to show them. Check that double-clicking a desktop item still opens it and that **Stay visible when fences are hidden** exempts the selected fence. Turn off **Hide fences with a desktop double-click** in the add-on's settings to disable the gesture.

The patched launcher passes an absolute `RUSTYFILES_EXE` to RustyFences. Press Space on a file to toggle DirectLook. Open **HyperSearch…** from the tray to use the host's file index. The add-on's own Peek search continues to search loaded fence items. For an isolated preview test, set `RUSTYFILES_LOOK_INSTANCE` to a unique value before launching the host.

Open **Settings…** in RustyFences, choose **Use RustyFiles appearance**, and apply the change. Change the theme, accent, text size, or material in the scratch RustyFiles profile, then check the fence and reopen its context menu. The patched build also publishes the popup material and the default densities and animation preference.

In the RustyFences **Desktop** settings, enable **Hide grouped RustyFiles desktop icons**. Drag a scratch desktop file into a group fence. The desktop tile should disappear and the item should remain in the fence. Remove the reference, hide the fence, or exit RustyFences. The desktop should show the tile in its original position. The patch filters the view's rendered and interactive tiles. The original items and their saved desktop placements remain in the host's layout.

For a read-only check with personal and Public Desktop items, omit `RUSTYFILES_DESKTOP_DIR` and open `--desktop-preview` in the test profile. Create a group from the tray, enable icon-only hiding, and turn off hiding through Windows attributes in that profile. When the pointer reaches a fence, a drag from the read-only preview or Public Desktop offers Copy and Link so the source remains on disk.
