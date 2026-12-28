# RustyFences

RustyFences is a Windows desktop organizer distributed as a separate RustyFiles add-on. Start with `README.md`, `PLAN.md`, `SKILLS.md`, and the user's latest preferences. Keep Rust, rf-gpui, rf-ui, rf-glass, and the native Windows API. The project excludes a plugin subsystem.

- Keep layout and membership logic separate from windows, OLE, and Win32 calls. Document the safety conditions for each `unsafe` block and enable the `windows` crate features that match the APIs in use.
- Use a test profile and test directory for window and file experiments. Changes to file attributes, the registry, startup behavior, or shared desktop permissions require a product decision and a way to undo them before enabling them on the real desktop.
- Keep group operations scoped to references. With portal file operations enabled, normal drag and drop copies and Shift requests a move. Deletion goes to the Recycle Bin without an additional confirmation. An unavailable Recycle Bin leaves the files in place.
- After making changes, run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`. Verify changes to desktop integration on Windows as well.
- Preserve the applicable licensing information and attribution when bringing over upstream code. See `SKILLS.md` for reference paths and tool suggestions.
- Use the project skills in `.agents/skills/` when touching their areas. Use `rustyfiles-integration` for the host patch and catalog, `windows-desktop-integration` for shell windows and displays, `rustyfences-engine` for layout and membership, `folder-portals` plus `filesystem-safety` for real file operations, `rustyfences-ui` for interface work, and `windows-testing` for Windows, performance and CI verification.
- Leave license selection, release publication, and upstream pull requests for the user's approval.
