# RustyFences roadmap

## First version

- Windows desktop fences with saved positions and appearance. At a monitor edge, a fence collapses to its title bar and expands on hover.
- Tab stacks that preserve each fence's contents, icon, and color. The add-on's appearance settings apply one material and title-bar opacity to all fences.
- Manual groups of references and read-only folder portals. Dropping an item onto a group adds a reference to the layout.
- A RustyFiles desktop menu command that creates a fence at the click position. The **Draw fence** tray command creates a fence from a rectangle drawn with the left mouse button.
- A separate add-on process, a layout stored in the user's profile, and an x64 ZIP package. [RustyFiles add-on documentation](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)

## Before submitting to the catalog

1. Use a Windows test profile to try the patched RustyFiles menu, dragging references from the desktop, `Win+D`, and restarting the shell. Check DPI changes, a monitor to the left of the primary display, and disconnecting a monitor.
2. Verify HyperGlass and the Windows materials on supported hardware and check the Acrylic fallback.
3. Choose a license for the add-on. Public CI builds the package from a tag. The catalog manifest requires the ZIP URL, SHA-256, and file size.

## Open decisions

- Should RustyFiles hide icons that belong to a group? Its desktop could apply this in its icon rendering. Changes to file attributes or shared desktop permissions require a separate decision and a way to undo them.
- How should dragging between groups, out onto the desktop, or into a portal work? Agree on when files may move and how to handle name conflicts.

## Code

- `src/layout.rs` defines fences, tab stacks, styles, and membership.
- `src/placement.rs` calculates monitor-edge snapping and the bounds of a collapsed fence.
- `src/native/` implements the windows, desktop integration, OLE drag and drop, settings, and the menu command handler.
- `integration/` contains the RustyFiles patch and test setup.
