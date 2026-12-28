---
name: rustyfiles-integration
description: Work on the RustyFiles add-on launcher, desktop patch, host theme, add-on catalog, or protocol compatibility for RustyFences.
---

# RustyFiles integration

- Read [the patch test setup](../../../integration/README.md) and the official add-on guide linked there. Verify the current upstream contract against the revision in `Cargo.toml` before using newer APIs.
- RustyFences runs in its own process. Maintain profile isolation and tolerate older hosts, missing `look.json`, and unavailable optional host services.
- Hide owned icons in the host's rendered and interactive tile projection. Keep the desktop's saved positions and restore a tile when no visible fence claims it or the add-on exits.
- Route desktop menu actions through the host's normal launcher. Capture screen coordinates at the initial event and test both popup modes. Verify inherited profile, theme, language, and look paths.
- Verify on a scratch desktop. Build and document catalog artifacts locally. License selection, releases, and upstream pull requests require the user's approval.
