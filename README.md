# RustyFences

RustyFences to dodatek do organizacji pulpitu Windows w RustyFiles. Strefa może grupować odnośniki do plików i skrótów lub pokazywać zawartość wybranego folderu.

## Uruchomienie na Windows

```powershell
cargo run --locked
```

Po uruchomieniu w zasobniku systemowym pojawia się ikona RustyFences.

- **Create fence** tworzy zwykłą strefę. **Draw fence…** włącza tryb, w którym przytrzymujesz lewy przycisk myszy i rysujesz prostokąt. Puść przycisk, aby utworzyć strefę, albo wciśnij Esc, aby anulować. Ten sam tryb można uruchomić przez `rustyfences.exe --draw-fence`.
- Przeciągnij pasek tytułu, aby zmienić położenie, lub dolny prawy róg, aby zmienić rozmiar. Strefa dosuwa się do krawędzi obszaru roboczego monitora i chowa do paska tytułu. Najedź na pasek, aby ją rozwinąć.
- Przeciągnij pasek tytułu jednej strefy na pasek drugiej lub wybierz **Stack with**. Przełączaj zawartość kartami. Aktywną kartę można wyłączyć z grupy przez **Detach active tab**.
- Pod prawym przyciskiem myszy na strefie zmienisz nazwę, ikonę, kolor i materiał. Dostępne są jednolite tło, Mica, Mica Alt oraz rozmycie Acrylic. Materiały systemowe zależą od wersji i ustawień Windows. Strefy domyślnie czytają kolory, materiał i typografię RustyFiles z `look.json`. Dla HyperGlass używają Acrylic.
- Przeciągnij plik, folder lub skrót na otwartą strefę, aby dodać do niej odnośnik. **Remove from fence** usuwa odnośnik. **Create folder fence…** pokazuje bieżącą zawartość folderu. Dwuklik otwiera plik lub folder. Widok folderu jest tylko do odczytu, a pliki pulpitu zachowują własne ikony.

Układ zapisuje się w `%APPDATA%\rustyfences\layout.json`. Do testów można wskazać osobny katalog przez `RUSTYFENCES_CONFIG_DIR`. Proces uruchomiony z `RUSTYFILES_CONFIG_DIR` używa podkatalogu `rustyfences` tego profilu.

## „Create fence” w menu pulpitu RustyFiles

[Poprawka do RustyFiles](integration/rustyfiles-create-fence.patch) dodaje pozycję do menu pustego pulpitu RustyFiles w wariantach Fluent i klasycznym. Opcja jest dostępna po zainstalowaniu dodatku i tworzy strefę przy punkcie kliknięcia. [Instrukcja testu z osobnym profilem](integration/README.md).

## Budowanie i testy

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- check-config examples/layout.json
.\package.ps1
```

`check-config` sprawdza strukturę układu, odwołania kart i niepuste ścieżki. Test Win32 używa osobnego, niewidocznego pulpitu Windows. Skrypt pakowania umieszcza plik ZIP w `dist` i wypisuje jego SHA-256 oraz rozmiar.

## Materiały referencyjne

- **RustyGroups 0.10.0** — `reference/rustygroups-source` (commit `1ad54fa7fc0dd9f31896a4e05973571b55c1a66b`) i `reference/rustygroups-0.10.0-x64.zip`. Pomoże sprawdzić kolejność okien względem RustyFiles i pakowanie dodatku. SHA-256 paczki `a862fc0ab6f9a0b34bbf3765df67fdcad32b7b27e6b923d368be51dad84b21e9`. [Wydanie RustyGroups](https://github.com/k1rkman/rustygroups/releases/tag/v0.10.0), [katalog RustyFiles](https://github.com/gelenmedya/rustyfiles/blob/main/addons.json)
- **PecoFence 0.5.7** — `reference/pecofence-source` (commit `7301651a6743ce260c88de71e6aef68f2ec4e873`) i `reference/pecofence-v0.5.7-x64-portable.zip`. Pomoże porównać portale, zwijanie stref, reguły i migawki układu. SHA-256 paczki `89df8e5fd9e8208b88951a6f439b78369daafa5f3b12e6dc41d604110fe2214b`. [Wydanie PecoFence](https://github.com/DayuanJiang/PecoFence/releases/tag/v0.5.7)

Oba repozytoria zachowują oryginalne licencje i noty. Git projektu pomija `reference/`.
