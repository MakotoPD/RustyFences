---
name: rustyfences-ui
description: Change RustyFences settings, menus, visual themes, fence rendering, previews, animations, or keyboard and pointer interactions.
---

# RustyFences UI

- Keep the pinned rf-gpui, rf-ui and rf-glass stack. Inspect the pinned source and RustyFiles controls before adopting GPUI examples from other versions.
- Match host look data where the user selects it. Preserve explicitly configured fence overrides, native fallback materials, and distinct hover, selected, focused, and disabled states.
- Keep painting, hit testing, marquee selection, and keyboard navigation on the same layout geometry. Use stable IDs for tabs, items, and settings controls.
- Decode icons and thumbnails outside the UI thread. Cache completed images and repaint affected surfaces after results arrive.
- Verify actual menu dismissal, in-place editing, animations, safe selection, and text rendering on the Windows test profile.
