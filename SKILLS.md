# Skille do projektu

| Skill | Zastosowanie |
| --- | --- |
| **`rust-best-practices` – Apollo GraphQL** | Główny wybór do pisania i przeglądu Rusta. Ownership, obsługa błędów, Clippy, testy i wydajność. Katalog skills.sh podawał ok. 29,7 tys. instalacji. [Katalog](https://www.skills.sh/apollographql/skills/rust-best-practices), [kod skilla](https://github.com/apollographql/skills/tree/main/skills/rust-best-practices) |
| **`computer-use:computer-use`** | Dostępny w Codex do końcowych prób interfejsu na Windows. Przyda się do sprawdzenia przeciągania, fokusu i `Win+D`. |
| **`rust-c-ffi-safety` – ytakano** | Dodatkowa lista kontrolna przy `unsafe`, uchwytach, wskaźnikach i callbackach. Źródło jest małe (22 gwiazdki przy sprawdzeniu). Używaj wybiórczo, zgodnie z kontraktem danego API Win32/COM i jego ABI. [Kod skilla](https://github.com/ytakano/rust_skills/tree/main/skills/rust-c-ffi-safety) |
| **`pecofence-cli` – PecoFence** | Opcjonalnie do porównania zachowania uruchomionego PecoFence na profilu testowym. W projekcie referencyjnym jest pod `reference/pecofence-source/skills/pecofence-cli/SKILL.md`. [Kod skilla](https://github.com/DayuanJiang/PecoFence/blob/v0.5.7/skills/pecofence-cli/SKILL.md) |

Opcjonalna instalacja skilla Apollo przez CLI z katalogu projektu. W kreatorze wybierz Codex i zakres projektu.

```powershell
npx skills add https://github.com/apollographql/skills --skill rust-best-practices
```

## Dokumentacja do Win32 i RustyFiles

- Bindingi `windows` od Microsoftu jako punkt wyjścia do integracji. [Rust for Windows](https://learn.microsoft.com/en-us/windows/dev-environment/rust/rust-for-windows), [repozytorium windows-rs](https://github.com/microsoft/windows-rs)
- Warstwa okna, monitory oraz przeciąganie. [SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos), [DPI](https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows), [RegisterDragDrop](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop), [SHGetKnownFolderPath](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath)
- Wymagania paczki, `look.json`, testowanie manifestu i zgłoszenie do katalogu. [Making a rustyfiles add-on](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md)
