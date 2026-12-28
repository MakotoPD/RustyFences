# RustyFences

RustyFences is a Windows desktop organizer add-on for RustyFiles. A fence can group files and shortcuts, show a folder or live file search, or hold a note or clock.

## Run on Windows

```powershell
cargo run --locked
```

Open the RustyFences menu from its icon in the Windows system tray.

- Choose **Create fence** to open a new fence. To set its size and position as you create it, choose **Draw fence…**, hold the left mouse button, and drag a rectangle. Release the button to create the fence or press Esc to cancel. You can also enter drawing mode with `rustyfences.exe --draw-fence`.
- Drag the title bar to move a fence or the lower-right corner to resize it. File tiles reflow while you drag. In **Settings → Snapping**, choose whether fences snap to monitor edges, other fences, or monitor center lines. You can also set the distance and gap or resize to whole rows and columns. Hold Alt while dragging to bypass snapping.
- Hover over the title to reveal the sort and roll controls. Double-click the title or click the roll arrow to collapse the fence to its title and file count. Hover over the strip for a temporary preview, or click the expand arrow to leave it open. Use **Fit to content** or **Lock position and size** from the fence menu.
- Drag one fence's title bar onto another or choose **Stack with** to combine them. Click a tab to switch to it, drag between tabs to reorder them, or drop it on another fence's title bar to move it there. Drag it into open space or choose **Detach active tab** to give it its own window.
- Drop files, folders, or shortcuts onto a group or group tab to add references. Drag an item from one group into another to move its reference. Use **Remove from fence** to remove a reference, or double-click an item to open it. Fences show original icons, image thumbnails, and PDF first pages. File operations inside groups affect the layout.
- Click an item to select it. Use Ctrl to toggle items, Shift to select a range, or drag a rectangle from blank space. Arrow keys move the keyboard focus, Ctrl+A selects all visible items, Ctrl+C copies the selection, and Ctrl+V adds file references from the clipboard to a group. Drag selected files to another program to copy or link them.
- A thin scrollbar appears on the right when you hover over a fence with more content than it can display. Scroll with the mouse wheel or touchpad, or drag the scrollbar thumb.
- Right-click a fence and choose **Rename…**, or press F2 while it has focus, to edit the name in its title bar. Press Enter to save or Esc to cancel. A new fence has a plain title. Use the **Icon** submenu to choose an image or show the folder or first item icon. **View** switches among Grid, List, and Details. Hold Ctrl and scroll to resize grid icons. **Sort by** offers name, type, date, and size. Use Ctrl+Tab or Ctrl+Shift+Tab to switch tabs.
- Hover over a menu entry with an arrow to open its submenu alongside it. Click outside the menu or press Esc to dismiss all levels.
- **Create folder fence…** opens a live, read-only view. Double-click a subfolder to open it in the same fence. The menu and Alt+Left, Alt+Right, and Alt+Up provide Back, Forward, and Up. Type in a focused fence, press Ctrl+F, or choose **Filter files…** to narrow the view. Press Esc to clear the filter.
- **Create smart fence** scans a chosen folder and its subfolders. Choose Recent files, Large files, Images, PDF documents, or a custom condition. From a group, choose **Add sorting rule…** to route references from a source folder. The newest matching rule takes priority.
- **Create note…** opens a note fence. Start a line with `[ ]` to make it a checklist item. Click the item to toggle it. **Create clock** shows the local time and date.

## Desktop and layout

- Choose **Peek and search…** from the tray, or press Ctrl+Alt+Space, to bring fences forward and look for files in their loaded contents.
- Use **Hide fences** in the tray or double-click blank space on the patched RustyFiles desktop. Use the same gesture again to reveal them. The **Stay visible when fences are hidden** option exempts a fence. Where Windows exposes virtual desktop information, the fence menu also lets you select a desktop.
- Use **Undo layout change** and **Redo layout change** in the tray, or Ctrl+Z and Ctrl+Y with a fence focused. In the tray, **Layout snapshots** saves and restores named snapshots and imports or exports full JSON configurations. Automatic snapshots preserve the previous layout before the first saved change of the day.

The layout is saved to `%APPDATA%\rustyfences\layout.json`. Set `RUSTYFENCES_CONFIG_DIR` to use a separate test directory. When launched with `RUSTYFILES_CONFIG_DIR`, RustyFences uses the `rustyfences` subdirectory of that profile.

## Appearance

Open **Settings…** from the tray or a fence and choose **Apply** to update all fences. The settings and context menus use RustyFiles' GPUI renderer, shared controls, and popup materials.

- Choose **Use RustyFiles appearance** to clear appearance overrides and follow the look published by the host in `look.json`, including custom theme colors. RustyFences checks the path provided by the launcher, the test or portable add-on folder, or `%LOCALAPPDATA%\rustyfiles-addons\look.json`. Changes appear within a few seconds. Settings reports whether a look is available for the profile.
- Override the theme, accent, font, text size, window material, menu density, item density, or animations. **Title bar opacity** sets the strength of the highlight shown on a hovered or collapsed title bar. The title and icons retain their opacity. The integration patch also exports the menu material, both densities, and animation preferences.
- Set **File names** to **Show** or **Hide** for the whole add-on. In each fence's context menu, **File names** lets that fence or tab follow the add-on setting or choose its own behavior.
- Choose Liquid Glass, Acrylic, Mica, Mica Alt, or Solid. The **Liquid Glass** page adjusts frost, tint, refraction, saturation, and surface strength or follows the RustyFiles values. Liquid Glass uses HyperGlass with an Acrylic fallback for fences. The title appears while the backdrop is prepared.
- Press Ctrl+F in Settings to find a control. **Interaction** sets the file-opening gesture, marquee selection, scrollbar visibility, hover previews, and desktop double-click behavior.
- Open **Fence options…** to adjust the selected fence or tab. The **Fences** settings page controls its view, sorting, icon size, file names, color, and title icon.

## Create fence in the RustyFiles desktop menu

The RustyFiles patch adds **Create fence** to both desktop background menus when the add-on is installed. It creates a fence at the click position and forwards blank desktop double-clicks to the running add-on. [Patch](integration/rustyfiles-create-fence.patch) · [Test profile setup](integration/README.md)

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
