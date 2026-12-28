---
name: windows-desktop-integration
description: Change or verify Win32 window placement, desktop ownership, virtual desktops, display topology, DPI, or Explorer restart behavior in RustyFences.
---

# Windows desktop integration

- Start with `src/native/window.rs`, `desktops.rs`, `system.rs`, and the pure geometry in `src/placement.rs`. Route window messages to the UI thread's event queue.
- Pair window, OLE registration, timer, and COM lifetimes. State pointer ownership, bounds and alignment, thread affinity, and callback reentrancy at each unsafe block.
- Use screen coordinates for display placement and client coordinates for hit tests. Cover negative origins, per-monitor DPI, a disconnected display, and restricted virtual-desktop APIs.
- Verify activation and desktop Z-order with the patched host and with Explorer. Keep standard Explorer integration limited to supported shell surfaces. Use the named test profile for live checks.
