# Plan dodatku do organizacji pulpitu

## Pierwsza wersja

- Strefy Windows z zapisywanym położeniem i wyglądem. Przy krawędzi strefa zwija się do paska tytułu i rozwija się po najechaniu.
- Zestawy kart z zachowaniem zawartości, ikony, koloru i materiału każdej strefy.
- Ręczne grupowanie odnośników oraz portale folderów w trybie odczytu. Przeciąganie do grupy dopisuje referencje w układzie.
- Tworzenie w punkcie kliknięcia przez pozycję w rozwijanym menu RustyFiles. Tryb Draw fence z zasobnika pozwala wskazać prostokąt lewym przyciskiem.
- Osobny proces dodatku, zapis w profilu użytkownika i pakiet ZIP x64. [Dokumentacja dodatków RustyFiles](https://github.com/gelenmedya/rustyfiles/blob/main/docs/addons.md).

## Przed zgłoszeniem do katalogu

1. Na profilu testowym Windows sprawdź menu w zmodyfikowanym RustyFiles, przeciąganie odnośników z pulpitu, zachowanie po `Win+D` oraz po restarcie powłoki. Sprawdź zmianę DPI, monitor po lewej i odłączenie monitora.
2. Sprawdź materiały systemowe na realnych oknach. RustyFiles oczekuje także obsługi HyperGlass i jego ustawień przy zgłoszeniu do katalogu.
3. Ustal licencję dodatku. Wydanie z tagu dostarczy paczkę z publicznego CI. Manifest katalogu wymaga adresu pliku ZIP, SHA-256 i rozmiaru.

## Otwarte decyzje

- Czy ikony przypisane do grupy mają znikać z powierzchni pulpitu RustyFiles? Jeśli tak, można rozszerzyć renderowanie ikon po stronie RustyFiles. Jakakolwiek zmiana atrybutów plików lub uprawnień wspólnego pulpitu wymaga odwracalnego działania i osobnej decyzji.
- Jak ma działać przeciąganie między grupami, na pulpit i do portali? Zmiany położenia plików wymagają uzgodnienia, także w razie kolizji nazw.

## Kod

- `src/layout.rs` zawiera model stref, kart, stylów i członkostwa.
- `src/placement.rs` oblicza dosunięcie do krawędzi monitora oraz obszar paska zwiniętej strefy.
- `src/native/` zawiera okna, integrację z pulpitem, przeciąganie OLE, ustawienia i obsługę przygotowanego polecenia z menu.
- `integration/` zawiera poprawkę RustyFiles i instrukcję testu.
