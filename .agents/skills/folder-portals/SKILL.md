---
name: folder-portals
description: Change how folder fences browse, watch, copy, move, recycle, rename, or display the real files at their current location.
---

# Folder portals

- Resolve the destination from the exact receiving tab and its current folder. A group drop only edits references. A portal requires explicit opt-in for real file operations.
- Normal portal drops copy. A Shift drop requests a move where that operation is enabled. Keep the drop source from deleting originals for a move the target owns.
- Route transfers through native Shell operations. Give conflicts safe names, expose progress and cancellation, and make partial completion identifiable.
- Honor the agreed recycle-only policy. Unavailable recycling leaves files in place. Never fall back to permanent deletion.
- Reconcile the directory through watcher events after local and external changes. Use an isolated fixture directory for transfer tests.
