---
name: rustyfences-engine
description: Implement fence membership, tabs, snapping, selection, layout history, sorting rules, smart fences, and engine performance in RustyFences.
---

# RustyFences engine

- Keep membership, geometry, sorting, and configuration data in `layout.rs`, `organize.rs`, and `placement.rs`. Drive Win32 and GUI details from the native layer.
- Preserve tab ownership, active-tab behavior, stored membership order, old configuration defaults, and undo/redo across feature changes.
- Keep automatic assignments as derived references. Persist explicit references and exclusions when the user changes them.
- Cache folder results by source and ignore stale worker completions. Use bounded workers and update only the scopes invalidated by file events or time-dependent rules.
- Use the checklist in [PLAN.md](../../../PLAN.md) to compare behavior with the current reference revisions before adding features.
