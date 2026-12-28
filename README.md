# RustyFences

RustyFences is a Windows desktop organizer add-on for RustyFiles. Each fence can group references to files and shortcuts or show the contents of a folder.

## Run on Windows

```powershell
cargo run --locked
```

Open the RustyFences menu from its icon in the Windows system tray.

- Choose **Create fence** to open a new fence. To set its size and position as you create it, choose **Draw fence…**, hold the left mouse button, and drag a rectangle. Release the button to create the fence or press Esc to cancel. You can also enter drawing mode with `rustyfences.exe --draw-fence`.
- Drag the title bar to move a fence and the lower-right corner to resize it. Near an edge of the monitor's work area, the fence snaps to the edge and collapses to its title bar. Rest the pointer on the bar briefly to expand it.
- Drag one fence's title bar onto another or choose **Stack with** to combine them. Click a tab to switch to it, drag between tabs to reorder them, or drop it on another fence's title bar to move it there. Drag it into open space or choose **Detach active tab** to give it its own window.
- Right-click a fence to change its name or color, choose a title icon file, or return to its folder or first item's icon. **View** switches between an icon grid and a list.
- Drop a file, folder, or shortcut onto an open fence to add a reference. Fences show original icons, image thumbnails, and the first page of PDFs. Use **Remove from fence** to remove a reference, or double-click it to open the item. **Create folder fence…** opens a read-only view of a folder's current contents. Desktop icons stay on the desktop.

The layout is saved to `%APPDATA%\rustyfences\layout.json`. Set `RUSTYFENCES_CONFIG_DIR` to use a separate test directory. When launched with `RUSTYFILES_CONFIG_DIR`, RustyFences uses the `rustyfences` subdirectory of that profile.

## Appearance

Open **Settings…** from the tray or a fence and choose **Apply** to update all fences. The settings and context menus use RustyFiles' GPUI renderer, shared controls, and popup materials.

- Choose **Use RustyFiles appearance** to clear appearance overrides and follow the look published by the host in `look.json`, including custom theme colors. RustyFences checks the path provided by the launcher, the test or portable add-on folder, or `%LOCALAPPDATA%\rustyfiles-addons\look.json`. Changes appear within a few seconds. Settings reports whether a look is available for the profile.
- Override the theme, accent, font, text size, window material, menu density, item density, or animations. Set **Title bar opacity** from 0% to 100%. The title and icons retain their opacity. The integration patch also exports the menu material, both densities, and animation preferences.
- Set **File names** to **Show** or **Hide** for the whole add-on. In each fence's context menu, **File names** lets that fence or tab follow the add-on setting or choose its own behavior.
- Choose Liquid Glass, Acrylic, Mica, Mica Alt, or Solid. The **Liquid Glass** page adjusts frost, tint, refraction, saturation, and surface strength or follows the RustyFiles values. Liquid Glass uses HyperGlass with an Acrylic fallback for fences. The title appears while the backdrop is prepared.

## Create fence in the RustyFiles desktop menu

The RustyFiles patch adds **Create fence** to both the Fluent and classic context menus for the desktop background. The command appears when the add-on is installed and creates a fence at the click position. [Patch](integration/rustyfiles-create-fence.patch) · [Test profile setup](integration/README.md)

## Build and test

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- check-config examples/layout.json
.\package.ps1
```

`check-config` validates the layout, tab references, and nonempty paths. The Win32 test runs on a separate, hidden Windows desktop. The packaging script writes a ZIP to `dist` and prints its SHA-256 and size.

The icon is embedded in `rustyfences.exe` and displayed in the Windows system tray. Tagged releases also include the original PNG as a separate asset for the RustyFiles add-on catalog. [Original icon](assets/rustyfences.png)
