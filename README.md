# RustyFences

RustyFences is a Windows desktop organizer add-on for RustyFiles. Each fence can group references to files and shortcuts or show the contents of a folder.

## Run on Windows

```powershell
cargo run --locked
```

Open the RustyFences menu from its icon in the Windows system tray.

- Choose **Create fence** to open a new fence. To set its size and position as you create it, choose **Draw fence…**, hold the left mouse button, and drag a rectangle. Release the button to create the fence or press Esc to cancel. You can also enter drawing mode with `rustyfences.exe --draw-fence`.
- Drag the title bar to move a fence and the lower-right corner to resize it. Near an edge of the monitor's work area, the fence snaps to the edge and collapses to its title bar. Hover over the bar to expand it.
- Drag one fence's title bar onto another or choose **Stack with** to combine them. Use the tabs to switch between fences. Choose **Detach active tab** to give the current tab its own window.
- Right-click a fence to change its name, icon, color, or material. Choose a solid background, Mica, Mica Alt, or Acrylic blur, depending on your Windows version and settings. By default fences follow the colors, material, and typography in RustyFiles' `look.json`. HyperGlass uses Acrylic as a fallback.
- Drop a file, folder, or shortcut onto an open fence to add a reference. Use **Remove from fence** to remove a reference, or double-click it to open the item. **Create folder fence…** opens a read-only view of a folder's current contents. Desktop icons stay on the desktop.

The layout is saved to `%APPDATA%\rustyfences\layout.json`. Set `RUSTYFENCES_CONFIG_DIR` to use a separate test directory. When launched with `RUSTYFILES_CONFIG_DIR`, RustyFences uses the `rustyfences` subdirectory of that profile.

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
