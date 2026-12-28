---
name: filesystem-safety
description: Review Windows paths, file identity, DOS aliases, links and reparse points, destructive Shell verbs, or persistent filesystem mutations in RustyFences.
---

# Filesystem safety

- Distinguish the path the user selected from comparison keys, file identities, and resolved targets. A hard-link file ID is useful for deduplication and cannot select which link to rename.
- Expand accessible DOS short names and handle extended drive and UNC spellings. Keep unresolved entries and the original spelling needed for file operations.
- Treat junctions and symlinks as entries. Avoid following reparse points during recursive scans. Keep link targets and their link names distinct when mutating the filesystem.
- Check same-path and destination-inside-source cases, name conflicts, cancellation, and filesystem changes between checking and applying. Never overwrite an existing destination as an incidental effect.
- Change file attributes or simulated registry data only in fixtures created for the current test.
