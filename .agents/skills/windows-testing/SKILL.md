---
name: windows-testing
description: Run and diagnose Windows builds, isolated desktop tests, UI checks, performance comparisons, CI, or package verification for RustyFences.
---

# Windows testing

- Check GitHub Actions for the changed commit and inspect the failing job log. Reproduce path and timing behavior on Windows before changing assertions.
- Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked` after significant changes.
- Use a private Win32 desktop for native window tests and scratch RustyFiles and RustyFences profiles for host checks. Close only the test processes you started.
- Test file identity separately from path spelling. Cover DOS short names when the volume supports them, alternate path prefixes, unavailable paths, and reparse-point rules.
- Compare performance with the same executable profile, file count, material, visibility, and sample duration. Record elapsed time, CPU time, memory, and whether GPU measurements were available.
