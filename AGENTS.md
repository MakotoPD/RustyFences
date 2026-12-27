# RustyFences

RustyFences is a Windows desktop organizer written in Rust for distribution as a separate RustyFiles add-on. Start with `README.md`, `PLAN.md`, and the user's latest preferences. RustyGroups and PecoFence in `reference/` are reference projects. The initial request only indicated that the user was unhappy with the existing behavior. Agree with the user on interaction details as they become relevant.

- Keep layout and membership logic separate from windows, OLE, and Win32 calls. Document the safety conditions for each `unsafe` block and enable the `windows` crate features that match the APIs in use.
- Use a test profile and test directory for window and file experiments. Changes to file attributes, the registry, startup behavior, or shared desktop permissions require a product decision and a way to undo them before enabling them on the real desktop.
- Keep icon grouping separate from operations that move files. Agree on drag-and-drop behavior for both types of fence.
- After making changes, run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`. Verify changes to desktop integration on Windows as well.
- Preserve the applicable licensing information and attribution when bringing over upstream code. See `SKILLS.md` for reference paths and tool suggestions.
