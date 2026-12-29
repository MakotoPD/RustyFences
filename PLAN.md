# RustyFences roadmap

## First version

- Windows desktop fences with saved positions and appearance. At a monitor edge, a fence collapses to its title bar and expands on hover.
- Tab stacks that preserve each fence's contents, icon, and color. The add-on's appearance settings apply one material and title-bar opacity to all fences.
- Manual groups of references and folder portals with opt-in file operations. Dropping an item onto a group adds a reference to the layout.
- A RustyFiles desktop menu command that creates a fence at the click position. The **Draw fence** tray command creates a fence from a rectangle drawn with the left mouse button.
- A separate add-on process, a layout stored in the user's profile, and architecture-specific ZIP packaging. [RustyFiles add-on documentation](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)

## Desktop tools

- Folder navigation, live smart folders, automatic assignment of references, and search across loaded fence items.
- One-click organization of the personal and public desktops. Repeat runs update the generated categories and preserve manually grouped references.
- Per-fence view and sorting, reference drops on tabs, manual roll-up, position locking, and fit to contents.
- Quick hide, virtual desktop binding, notes and clock, undo and redo, snapshots, and configuration import and export.

## Stabilization

- Group drops and saved layouts normalize local short paths and deduplicate existing local Windows objects by file ID. Reparse-point entries retain their own identity. Unavailable paths keep their spelling.
- Portal and smart scans use debounced filesystem events and a bounded worker pool. A slower verification scan covers missed notifications, unavailable watches, and age-dependent filters.
- Windows Hidden attributes are respected by every file view. The optional hidden-file view displays those entries at half opacity.
- Grouped files on the personal desktop are hidden by default using the Windows Hidden attribute. Group fences show the files they hide, and a recovery journal lets the add-on restore visibility. Desktop preferences let users turn this behavior off.
- Portal drops support native copy and opt-in Shift-move with safe conflict renaming. Opt-in deletion uses the Shell's recycle verb.
- Icon and thumbnail workers and decoded images have explicit queue and cache limits. [Windows measurements](integration/performance.md)
- The settings window applies edits while fences remain interactive. Desktop, portal, and layout controls are reachable from its search, and accent and fence colors have preset swatches.
- Standalone packages check stable GitHub releases in the background and install a verified x64 or ARM64 update after a clean exit. RustyFiles catalog installs use host-managed updates.
- Optional Windows startup follows the installed RustyFiles catalog version and is removed when the add-on is uninstalled.

## Before submitting to the catalog

1. Use a Windows test profile to try the patched RustyFiles menu, dragging references from the desktop, `Win+D`, and restarting the shell. Check DPI changes, a monitor to the left of the primary display, and disconnecting a monitor.
2. Verify HyperGlass and the Windows materials on supported hardware and check the Acrylic fallback.
3. Publish an approved version tag to build both ZIPs and generate the changelog and catalog manifest. Test Install, Open, and Remove with the catalog override. [Release and submission checklist](integration/README.md#publish-a-release-and-submit-it-to-rustyfiles)

## Open decisions

- A host extension point for desktop icon visibility would allow path-based hiding in official RustyFiles builds.
- Dragging between groups moves references. Dragging out of a fence to another application advertises copy or link.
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
| Desktop and fences | First-run setup with appearance and organization previews, desktop menu creation, icon ownership in the patched RustyFiles desktop view, draw-to-create, assisted desktop or folder organization, snap, alignment guides, optional overlap prevention for single fences and group movement, temporary push under hover previews, lock, fit, adjustable roll and hover behavior, quick hide, virtual desktops, Peek, auto-height, auto-hide, group selection and movement, and swapping layouts between connected displays | Desktop marquee during normal desktop use and desktop and virtual desktop transition options |
| Views and appearance | Grid, List and Details, date grouping, folders-first sorting, adjustable and individually hideable Details columns, thumbnails and labels, title icons, tint, shared material and opacity, scrollbars, per-fence typography and alignment, icon spacing, and maximum grid columns | Extra palettes, resize reflow animations, and per-state appearance options |
| Tabs and folders | Stack, detach, reorder, keyboard cycling, optional hover switching, reference drops on tabs, optional native copy and Shift-move drops, recycle-only deletion, folder navigation, opening a folder in another tab, and type-to-filter | Tab rail positions |
| Item handling | File selection and marquee, keyboard navigation and focus between fences, file tooltips, clipboard, drag copies and links, batch reference moves and removals, properties, containing folders, Windows classic file menu, file and folder renames with undo/redo, and Space to preview through DirectLook, Seer or QuickLook | Shell actions integrated into the themed menus, file-operation and undo coverage beyond rename, and navigation within open external previews |
| Rules, search and smart fences | Reference routing, rule editor and priority, name, wildcard, file type, size, age and shortcut target predicates, editable smart searches and result limits, filter and Peek search, and a launcher for RustyFiles HyperSearch | Index results inside RustyFences, Everything and pinyin indexing, and system dialog navigation |
| Settings, profiles and CLI | Appearance, Liquid Glass, snapping and interaction settings, searchable settings, batch fence appearance and behavior, JSON import/export, snapshots, automatic backups, display swaps and manual display profiles, CLI visibility controls, and JSON inspection | Complete command and schema coverage, migration, automatic profile switching with stable monitor identities, plus RustyFiles catalog options for startup and update behavior |
| Built-in tools | Notes, to-dos, clocks, and opt-in script fences with plain-text output, periodic updates, and manual refresh | Script output controls and actions, streaming scripts, and tool-specific settings |

Plugin support is outside the RustyFences scope.
