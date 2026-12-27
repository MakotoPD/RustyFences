# Project skills and references

| Skill | Use |
| --- | --- |
| **`rust-best-practices` by Apollo GraphQL** | Rust development and review with guidance on ownership, error handling, Clippy, testing, and performance. [Directory entry](https://www.skills.sh/apollographql/skills/rust-best-practices) · [Skill source](https://github.com/apollographql/skills/tree/main/skills/rust-best-practices) |
| **`computer-use:computer-use`** | Available in Codex for Windows UI checks such as dragging, focus, and `Win+D`. |
| **`rust-c-ffi-safety` by ytakano** | Checklist for `unsafe`, handles, pointers, and callbacks. Apply the parts that match the Win32 or COM API contract and ABI. [Skill source](https://github.com/ytakano/rust_skills/tree/main/skills/rust-c-ffi-safety) |
| **`pecofence-cli` by PecoFence** | Optional for comparing behavior with PecoFence on a test profile. The local copy is at `reference/pecofence-source/skills/pecofence-cli/SKILL.md`. [Skill source](https://github.com/DayuanJiang/PecoFence/blob/v0.5.7/skills/pecofence-cli/SKILL.md) |

To install the Apollo skill, run this command from the project directory and select Codex with project scope.

```powershell
npx skills add https://github.com/apollographql/skills --skill rust-best-practices
```

## Win32 and RustyFiles documentation

- Microsoft's `windows` bindings for native integration. [Rust for Windows](https://learn.microsoft.com/en-us/windows/dev-environment/rust/rust-for-windows) · [windows-rs repository](https://github.com/microsoft/windows-rs)
- Windows, monitors, and drag and drop. [SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos) · [DPI](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows) · [RegisterDragDrop](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop) · [SHGetKnownFolderPath](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath)
- Package requirements, `look.json`, manifest testing, and catalog submissions. [Making a RustyFiles add-on](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)
