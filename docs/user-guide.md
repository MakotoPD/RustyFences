# RustyFences user guide

## First launch

The welcome screen dims the primary display on the first normal launch of a new profile. Choose a theme, a window material, and how to start on the desktop on separate screens. Each choice has a live sample preview. **Finish setup** saves your choices. **Skip setup** opens the add-on with its defaults.

Open **Settings → About → Run introduction** to revisit the walkthrough with your current appearance. The walkthrough uses sample files. Choose **Group files automatically → Organize desktop files** to group your own files immediately. **Undo** from the tray restores their previous fence assignments.

Automatic organization scans the personal and public desktop folders across all displays. It creates groups for games, programs, documents, photos, projects, folders, and other items. Shortcut destinations and launch arguments help identify games. Photoshop and Affinity documents and recognized SSH key files go into **Documents**. Files stay in place. Desktop visibility follows the options in **Settings → Desktop**.

Use **Tray icon → Organize files… → Organize desktop files** to run the same operation later. It updates recognized automatic groups and preserves separate manual groups. Legacy automatic groups can be recognized by their default titles and unchanged group styling when all their references are desktop files.

## Start with Windows

Turn on **Start with Windows** in the RustyFences tray menu. RustyFences starts in the background when you sign in, alongside RustyFiles when its own startup option is enabled. The same menu item removes the RustyFences shortcut. The RustyFiles add-on catalog keeps using the currently installed version after an update, and the add-on removal command clears the startup shortcut.

## Working with fences

Open the RustyFences menu from its icon in the Windows system tray.

- Choose **Create fence** to open a new fence. To set its size and position as you create it, choose **Draw fence…**, hold the left mouse button, and drag a rectangle. Release the button to create the fence or press Esc to cancel. You can also enter drawing mode with `rustyfences.exe --draw-fence`.
- Drag the title bar to move a fence or the lower-right corner to resize it. File tiles reflow while you drag. In **Settings → Snapping**, choose whether fences snap to monitor edges, other fences, or monitor center lines. Set the distance and gap, show alignment guides, or resize to whole rows and columns. Turn off **Allow fences to overlap** to keep clearance when creating, moving, or resizing fences. A selection of fences moves together and holds its last clear position if another fence blocks the drag. Hold Alt while dragging to bypass snapping.
- Hover over the title to reveal the sort and roll controls. Double-click the title or click the roll arrow to collapse the fence to its title and file count. Hover over the strip for a temporary preview, or click the expand arrow to leave it open. Use **Fit to content** or **Lock position and size** from the fence menu.
- Drag one fence's title bar onto another or choose **Stack with** to combine them. Click a tab to switch to it, drag between tabs to reorder them, or drop it on another fence's title bar to move it there. Drag it into open space or choose **Detach active tab** to give it its own window.
- Drop files, folders, or shortcuts onto a group or group tab to add references. A rolled-up group's title bar also accepts drops. Drag an item from one group into another to move its reference. Use **Remove from fence** to remove a reference, or double-click an item to open it. Fences show original icons, image thumbnails, and PDF first pages.
- Click an item to select it. Use Ctrl to toggle items, Shift to select a range, or drag a rectangle from blank space. Arrow keys move the keyboard focus, Ctrl+A selects all visible items, Ctrl+C copies the selection, and Ctrl+V adds file references from the clipboard to a group. Drag selected files to another program to copy or link them.
- A thin scrollbar appears on the right when you hover over a fence with more content than it can display. Scroll with the mouse wheel or touchpad, or drag the scrollbar thumb.
- Right-click a fence and choose **Rename…**, or press F2 with no items selected, to edit the name in its title bar. Press Enter to save or Esc to cancel. F2 with a single item selected renames that file or folder on disk and updates its references. The item menu also opens the Windows file menu. Press Space to preview a selected item through the host's DirectLook or through a running Seer or QuickLook.
- Fence labels omit `.lnk` and `.url` for shortcuts. When you rename a shortcut, edit its displayed name and RustyFences keeps its original extension.
- A new fence has a plain title. The **Icon** submenu sets an image or uses the folder or first item icon. **View** switches among Grid, List, and Details. Hold Ctrl and scroll to resize grid icons. **Sort by** offers name, type, date, and size, plus **Group by date** and **Folders first**. Use Ctrl+Tab or Ctrl+Shift+Tab to switch tabs and F6 or Shift+F6 to move between visible fences.
- In **Settings → Fences → Grid label lines**, choose two or three lines for the selected fence or tab. Hover over a file to see its full name when file tooltips are enabled.
- Hover over a menu entry with an arrow to open its submenu alongside it. Click outside the menu or press Esc to dismiss all levels.
- **Create folder fence…** opens a live folder view. Double-click a subfolder to navigate within the view, or use **Open folder in a new tab**. The navigation bar keeps **Back**, **Forward**, and **Up** in the same positions and dims unavailable actions. You can also use Alt+Left, Alt+Right, and Alt+Up. Type in a focused fence, press Ctrl+F, or choose **Filter files…** to narrow the view. Press Esc to clear the filter.
- Enable **Copy dropped files into this folder** per folder fence or tab to copy files into the folder you are viewing. Enable **Allow Shift-drag to move files** to move with Shift held. Windows keeps existing files when names clash and shows its progress and cancellation controls for longer transfers.
- Enable **Enable Move to Recycle Bin** in a folder fence's menu to use **Move to Recycle Bin** on selected items or press Delete. If Windows cannot recycle an item, it stays in place and RustyFences reports the error.
- **Create smart fence** offers Recent files, Large files, Images, PDF documents, and custom searches. Set the search folder, recursion, result limit, name or wildcard, extension, size range, age, item type, or shortcut target in **Edit smart fence…**. From the tray, **Manage sorting rules…** creates, edits, deletes, and reorders rules for routing references. The first matching rule takes priority.
- Open **Organize files…** from the tray to review suggested fences for the desktop or a folder you choose. Create all the suggested groups or select one. The groups store references to the original files.
- **Create note…** opens a note fence. Start a line with `[ ]` to make it a checklist item. Click the item to toggle it. **Create clock** shows the local time and date. **Create script fence…** displays the output of a local PowerShell, Python, JavaScript, or executable file. Use **Run script** to enable it for the current session, **Refresh script** to run it on demand, and **Stop script** to disable it. The refresh interval can be set from 1 to 1440 minutes. Windows PowerShell applies its configured execution policy.

## Desktop and layout

- Choose **Peek and search…** from the tray, or press Ctrl+Alt+Space, to bring fences forward and look for files in their loaded contents.
- Use **Hide fences** in the tray or double-click blank space on the patched RustyFiles desktop. Use the same gesture again to reveal them. The **Stay visible when fences are hidden** option exempts a fence. Where Windows exposes virtual desktop information, the fence menu also lets you select a desktop.
- Use **Undo** and **Redo** in the tray, or Ctrl+Z and Ctrl+Y with a fence focused, for layout changes and file renames performed by RustyFences. In the tray, **Layout snapshots** saves and restores named snapshots and imports or exports full JSON configurations. Automatic snapshots preserve the previous layout before the first saved change of the day.
- **Swap display layouts** exchanges fence positions between two connected monitors. **Show empty fences** temporarily reveals fences hidden by **Hide when empty**.
- **Display profiles** saves a layout for the current monitor arrangement, work areas, and scaling. Restore a saved layout from the same menu.
- Ctrl-click fence titles or use **Select fences by area…** from the tray to select more than one fence. Drag a selected title to move unlocked fences together. Press Esc to clear the selection.

The layout is saved to `%APPDATA%\rustyfences\layout.json`. Set `RUSTYFENCES_CONFIG_DIR` to use a separate test directory. When launched with `RUSTYFILES_CONFIG_DIR`, RustyFences uses the `rustyfences` subdirectory of that profile.

## Automatic updates

Extract the full standalone ZIP to a writable folder and keep `rustyfences-portable.json` beside `rustyfences.exe`. RustyFences checks the public GitHub release feed daily in the background and retries if the check fails. It downloads a newer stable release for the installed processor, verifies its size and SHA-256, and waits for you to close the app.

Use **Exit RustyFences** in the tray menu after a download to finish installing the update. The new version starts the next time you open RustyFences, with your existing layout and settings. If another copy is running from the same folder, close it before reopening the app.

To turn off checks and installation for the standalone copy, remove `rustyfences-portable.json` while the app is closed, or launch it with `RUSTYFENCES_DISABLE_UPDATES=1`. Copies installed through the RustyFiles add-on catalog receive updates through RustyFiles.

## Appearance

Open **Settings…** from the tray or a fence and choose **Apply** to save changes. Keep the window open to make further changes or use the fences alongside it. **Close** discards edits made after the last apply. The settings and context menus use RustyFiles' GPUI renderer, shared controls, and popup materials.

- Choose **Use RustyFiles appearance** to clear appearance overrides and follow the look published by the host in `look.json`, including custom theme colors. RustyFences checks the path provided by the launcher, the test or portable add-on folder, or `%LOCALAPPDATA%\rustyfiles-addons\look.json`. Changes appear within a few seconds. Settings reports whether a look is available for the profile.
- Override the theme, accent, font, text size, window material, menu density, item density, or animations. **Title bar opacity** sets the strength of the highlight shown on a hovered or collapsed title bar. The title and icons retain their opacity. The integration patch also exports the menu material, both densities, and animation preferences.
- Set **File names** to **Show** or **Hide** for the whole add-on. In each fence's context menu, **File names** lets that fence or tab follow the add-on setting or choose its own behavior.
- Choose Liquid Glass, Acrylic, Mica, Mica Alt, or Solid. The **Liquid Glass** page adjusts frost, tint, refraction, saturation, and surface strength or follows the RustyFiles values. Liquid Glass uses HyperGlass with an Acrylic fallback for fences. The title appears while the backdrop is prepared.
- Press Ctrl+F in Settings to find a control. **Interaction** sets the file-opening gesture, marquee selection, scrollbar visibility, file tooltips, hover previews and their delays, hover tab switching, roll animation speed, and double-click behavior. **Push fences below a preview** temporarily clears room below a fence as its hover preview opens.
- RustyFences omits hidden files by default. Turn on **Show hidden files** on the **Desktop** settings page to include them with dimmed icons and labels. The setting affects group fences, folder portals and smart searches.
- Choose **Settings → Appearance → Language** to set a language for RustyFences, then select **Apply**. The default **Follow RustyFiles** uses the language from `look.json` or the launcher's `--lang` argument. A standalone copy follows the Windows display language by default. All 49 RustyFiles language choices are available. Strings that lack a translation appear in English.
- Open **Fence options…** to adjust a fence or tab. The **Fences** settings page controls view, sorting, icon size and spacing, maximum grid columns, file names and alignment, title alignment, font and text size, color, and title icon. Each Details column can be resized or hidden. **Fit height automatically** adjusts the open height to the contents. **Hide when empty** hides a fence when all its tabs are empty. Use **Edit multiple fences** to apply a setting to selected fences or all fences.
- Choose a color swatch or open the custom color picker for the add-on accent or an individual fence. The **Fences** page also shows copy, Shift-move, and Recycle Bin controls for a selected folder portal.
- Open **Layouts and backups** to manage sorting rules, snapshots, display profiles, or configuration import and export.
- Open **About** for the installed version, creator, source code, and license.

## Hide grouped desktop files

**Hide grouped desktop files using Windows attributes** is on by default and can be changed in **Settings → Desktop**. RustyFences sets the **Hidden** attribute on regular files and shortcuts that are directly on your personal desktop and referenced by a visible group. The files stay in their original locations and appear normally within group fences.

Folders and items on the Public Desktop stay visible when you use this setting alone. The RustyFiles desktop integration can hide their icons in the desktop view.

Remove the reference, hide the last fence containing it, turn the option off, or exit RustyFences to restore the file's visibility. After a forced exit, reopening RustyFences reconciles the recorded changes. Running `rustyfences.exe --quit` with the same profile also restores visibility when the app is already closed.

The option applies to files RustyFences hides itself. Existing hidden files follow **Show hidden files** in the add-on. RustyFiles or Explorer can still show a desktop file if its own setting to show hidden files is enabled. The patched RustyFiles host also offers icon-only hiding through **Hide grouped RustyFiles desktop icons**.

## Create fence in the RustyFiles desktop menu

The RustyFiles patch adds **Create fence** to both desktop background menus when the add-on is installed. It creates a fence at the click position and forwards blank desktop double-clicks to the running add-on. [Desktop patch](../integration/rustyfiles-create-fence.patch) · [Test profile setup](../integration/README.md)

With the patched host, enable **Hide grouped RustyFiles desktop icons** to show grouped items through their fences. RustyFiles reveals each desktop tile again when the last visible fence containing that item is hidden or the add-on closes. The standard Windows Explorer desktop continues to show its own icons.

The patched host also supplies its executable so the tray can open **HyperSearch…** and Space on a selected file can use DirectLook.
