# RustyFences roadmap

## First version

- Windows desktop fences with saved positions and appearance. At a monitor edge, a fence collapses to its title bar and expands on hover.
- Tab stacks that preserve each fence's contents, icon, and color. The add-on's appearance settings apply one material and title-bar opacity to all fences.
- Manual groups of references and read-only folder portals. Dropping an item onto a group adds a reference to the layout.
- A RustyFiles desktop menu command that creates a fence at the click position. The **Draw fence** tray command creates a fence from a rectangle drawn with the left mouse button.
- A separate add-on process, a layout stored in the user's profile, and an x64 ZIP package. [RustyFiles add-on documentation](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)

## Desktop tools

- Folder navigation, live smart folders, automatic assignment of references, and search across loaded fence items.
- Per-fence view and sorting, reference drops on tabs, manual roll-up, position locking, and fit to contents.
- Quick hide, virtual desktop binding, notes and clock, undo and redo, snapshots, and configuration import and export.

## Before submitting to the catalog

1. Use a Windows test profile to try the patched RustyFiles menu, dragging references from the desktop, `Win+D`, and restarting the shell. Check DPI changes, a monitor to the left of the primary display, and disconnecting a monitor.
2. Verify HyperGlass and the Windows materials on supported hardware and check the Acrylic fallback.
3. Choose a license for the add-on. Public CI builds the package from a tag. The catalog manifest requires the ZIP URL, SHA-256, and file size.

## Open decisions

- Should RustyFiles hide icons that belong to a group? Its desktop could apply this in its icon rendering. Changes to file attributes or shared desktop permissions require a separate decision and a way to undo them.
- Dragging between groups moves references. Agree on file operations for dragging onto the desktop or into a folder portal, including conflict handling.
- System-wide indexing and Windows file-dialog integration require their own integration work.

## Code

- `src/layout.rs` defines fences, tab stacks, styles, and membership.
- `src/placement.rs` calculates monitor-edge snapping and the bounds of a collapsed fence.
- `src/organize.rs` implements folder history, smart scans, and rule matching. `src/native/features.rs` connects these features to Windows and hosts layout tools. `src/native/interface/find.rs` implements the shared search and text dialog.
- `src/native/` implements the windows, desktop integration, OLE drag and drop, settings, and the menu command handler.
- `integration/` contains the RustyFiles patch and test setup.

## Upstream behavior

| Behavior | PecoFence source |
| --- | --- |
| Portal navigation, smart fences, automatic rules | `crates/app/src/app/portals.rs`, `crates/core/src/smart.rs`, `crates/core/src/rules.rs` |
| Docking and desktop overlays | `crates/app/src/fence_window/snap.rs`, `crates/app/src/peek.rs`, `crates/app/src/desktop_peek.rs` |
| Search, undo, and virtual desktops | `crates/app/src/peek_search.rs`, `crates/app/src/app/undo.rs`, `crates/core/src/vdesk.rs`, `crates/platform/src/wallpaper.rs` |
| Title editing, live resize, and menus | `crates/app/src/rename.rs`, `crates/app/src/fence_window/handler/nc.rs`, `crates/app/src/app/menus.rs` |
| File selection, keyboard navigation, and settings search | `crates/app/src/fence_window/selection.rs`, `crates/app/src/fence_window/handler/keyboard.rs`, `ui/settings.html` |

## Feature parity checklist

The comparison follows `docs/FEATURES.md` at revision `7301651` of the upstream project.

| Area | Available in RustyFences | Parity work |
| --- | --- | --- |
| Desktop and fences | Desktop menu creation, draw-to-create, snap, lock, fit, roll-up and hover, quick hide, virtual desktops and Peek | Desktop icon ownership through the RustyFiles host, first-run organization, unrestricted desktop marquee, multiple-fence selection, auto-height and auto-hide, overlap and push policies, docking guides, per-display layout swapping, and desktop and virtual desktop transition options |
| Views and appearance | Icons, List and Details, file labels and thumbnails, title icons, tint, shared material and opacity settings, scrollbars | Adjustable columns and grouping, title and label alignment, per-fence font and sizing controls, extra palettes, resize reflow animations, and per-state appearance options |
| Tabs and folders | Stack, detach, reorder, keyboard cycling, drops onto tabs, folder navigation and type-to-filter | Tab rail positions and hover switching, opening folders in a grouped tab, and configurable portal file operations |
| Item handling | Click, Ctrl and Shift selection, marquee, keyboard navigation, clipboard, drag copies and links to other applications, batch reference moves and removals, item properties and containing folders | Full shell context menus, file operations and undo, QuickLook, tooltips, file rename, native folder drops, and cross-fence keyboard focus |
| Rules, search and smart fences | Reference routing, name and wildcard predicates, basic smart presets, filter and Peek search | Rule editor and ordering, shortcut predicates, smart editors and result settings, Everything and pinyin indexing, and system dialog navigation |
| Settings, profiles and CLI | Appearance, Liquid Glass, snapping and interaction settings, searchable settings, per-fence view and appearance options, JSON import/export, snapshots, daily backups, basic CLI | Multi-fence settings, complete command and schema coverage, layout swaps and migration, per-monitor profiles, plus RustyFiles catalog options for startup and update behavior |
| Built-in tools | Notes, to-dos and clocks with tab support | Script fences |

Plugin support is outside the RustyFences scope.
