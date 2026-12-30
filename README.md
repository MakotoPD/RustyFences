<p align="center">
  <img src="assets/rustyfences.png" width="104" height="104" alt="RustyFences application icon">
</p>

<h1 align="center">RustyFences</h1>

<p align="center">Tabbed desktop organization for Windows and RustyFiles.</p>

<p align="center">
  <a href="#get-started">Get started</a> ·
  <a href="docs/user-guide.md">User guide</a> ·
  <a href="#known-issues">Known issues</a> ·
  <a href="https://github.com/MakotoPD/RustyFences/actions/workflows/windows.yml">Windows builds</a>
</p>

[![Dark Liquid Glass workspace with tabbed files, a transparent folder list, a checklist, a clock, and PDF thumbnails](assets/showcase/liquid-glass-dark.png)](assets/showcase/liquid-glass-dark.png)

*Dark Liquid Glass with tabbed files, a live folder in Details view, a smart PDF fence, a checklist, and a clock.*

[![Light Liquid Glass workspace with a folder portal in Details view, a reference library, a checklist, and a rolled-up archive](assets/showcase/liquid-glass-light.png)](assets/showcase/liquid-glass-light.png)

*Light Liquid Glass with folder navigation, PDF thumbnails, a checklist, and a rolled-up archive.*

RustyFences lets you arrange files, shortcuts, and live folders in small desktop panels. Stack related panels into tabs, tuck a fence against a screen edge, or roll it up and hover to see what's inside.

## What you can do

| Feature | How it works |
| --- | --- |
| **Groups and tabs** | Collect references to files, folders, and shortcuts while keeping the originals in place. Stack fences, reorder tabs, and customize each title and icon. |
| **Folder portals** | Browse a folder from the desktop and see changes as they happen. Enable Windows copy, Shift-drag move, and Recycle Bin actions per portal. |
| **Smart fences** | Show matching files by name, type, size, or age. Use sorting rules to route new references to a fence. |
| **Desktop tools** | Keep a checklist or clock on the desktop, search fence contents with Peek, and save layouts for different monitor setups. |
| **Appearance** | Follow RustyFiles' theme or choose Liquid Glass, Acrylic, Mica, Mica Alt, or Solid. Set title-bar opacity globally and adjust file names, views, and colors per fence. |

## Get started

Install **RustyFences** from the **Add-ons** page in RustyFiles. For a standalone installation, follow these steps.

1. Download the ZIP for your Windows architecture from [GitHub Releases](https://github.com/MakotoPD/RustyFences/releases). For a development build, open a successful [Windows build](https://github.com/MakotoPD/RustyFences/actions/workflows/windows.yml) and extract the package ZIP inside its artifact.
2. Run **rustyfences.exe**. On a new profile, preview the appearance and choose whether to organize the desktop, start with an empty fence, or skip setup.
3. Open the Windows system tray menu to choose **Create fence** for a group, **Draw fence…** for a custom size, or **Create folder fence…** to browse a live folder.

Drag a title to move its fence and the lower-right corner to resize it. Double-click a title to roll it up. Hover to peek inside, or click the expand arrow to leave it open. See the [user guide](docs/user-guide.md) for shortcuts, file operations, and settings.

Standalone packages check GitHub for stable updates in the background. After a verified update downloads, close RustyFences from the tray to install it. Open RustyFences again to use the new version. RustyFiles manages updates for copies installed through its add-on catalog.

## RustyFiles integration

The [desktop integration patch](integration/rustyfiles-create-fence.patch) adds **Create fence** to both RustyFiles desktop menus and passes the original click coordinates to the add-on. The patched host can also hide desktop tiles that belong to visible fences, and it connects RustyFences to DirectLook and HyperSearch.

The tray menu works on a standard Windows desktop. By default RustyFences [hides grouped desktop files](docs/user-guide.md#hide-grouped-desktop-files) using the Windows Hidden attribute. With a compatible RustyFiles host, RustyFences follows the theme, accent, font, and language published in **look.json**. See the [integration guide](integration/README.md) for test profiles, installation, and catalog packaging.

## Known issues

| Symptom | Details and workarounds |
| --- | --- |
| Fences briefly disappear after a desktop click in v0.1.0 | Reported with the RustyFiles desktop cover enabled and other windows minimized. Development builds react to desktop window-order changes as they happen. [Issue #4](https://github.com/MakotoPD/RustyFences/issues/4) |
| Some grouped icons stay on the desktop | On standard RustyFiles and Windows desktops, attribute-based hiding applies to regular files and shortcuts directly on your personal desktop. Folders and items on the Public Desktop stay visible. A desktop that shows hidden files may still display grouped files. The [patched RustyFiles host](integration/README.md#test-the-patched-host) supports icon-only hiding for those items. |
| A folder or shortcut from the Public Desktop will not drag into a fence | RustyFiles can limit those drags to repositioning the desktop icon. For an item you can access in File Explorer, copy it there and press **Ctrl+V** in a group fence to add a reference. The host patch also supports dragging these items into a fence. |
| A rolled-up fence rejects a drop in v0.1.0 | Click the expand button and drop the item into the open group. A fix is available in [development builds](https://github.com/MakotoPD/RustyFences/actions/workflows/windows.yml). |
| Long file names are cut off in Grid view | Hover over a file to see its full name, or switch to **List** or **Details**. Development builds also offer three-line labels in **Settings → Fences → Grid label lines**. [Issue #3](https://github.com/MakotoPD/RustyFences/issues/3) |

Use **Remove** in the RustyFiles add-on catalog to uninstall. If you delete the add-on folder by hand while Windows attribute hiding is active, some desktop files may stay hidden. Run `rustyfences.exe --quit` from a copy using the same profile to restore their visibility. [File visibility and recovery](docs/user-guide.md#hide-grouped-desktop-files)

## Feedback

[Search existing issues](https://github.com/MakotoPD/RustyFences/issues) or [open an issue](https://github.com/MakotoPD/RustyFences/issues/new/choose) to report a bug, suggest a feature, or flag a documentation or translation problem.

## Build and test

On Windows, install Rust through rustup and the MSVC C++ build tools. Use the toolchain pinned in this repository.

~~~powershell
cargo run --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
~~~

Run the packaging script to write an x64 ZIP and its matching updater asset to `dist`, with SHA-256 and size for both files. Pass `-Architecture arm64` on a system with the ARM64 Rust target and MSVC tools.

~~~powershell
.\package.ps1
~~~

To validate a layout, run `cargo run --locked -- check-config examples/layout.json`. Use `rustyfences.exe config show` or `rustyfences.exe fence list` to inspect the current profile as JSON. The native integration test uses a separate Windows desktop.

Layouts are stored at `%APPDATA%\rustyfences\layout.json`. Set `RUSTYFENCES_CONFIG_DIR` to use an isolated profile. When launched with `RUSTYFILES_CONFIG_DIR`, the add-on uses the `rustyfences` subdirectory of that profile. Removing the add-on preserves layouts and user files.

## License

RustyFences is created by [MakotoPD](https://makoto.com.pl) and licensed under the [GNU Affero General Public License, version 3](LICENSE). Each ZIP includes the license and third-party notices.

Release notes are maintained in [release.txt](release.txt). The [integration guide](integration/README.md#publish-a-release-and-submit-it-to-rustyfiles) describes tagged GitHub builds and the RustyFiles catalog submission.
