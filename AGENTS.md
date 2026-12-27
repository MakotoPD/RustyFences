# RustyFences

Budujemy w Ruście organizer pulpitu Windows, który docelowo można dystrybuować jako osobny addon RustyFiles. Zacznij od `README.md`, `PLAN.md` i najnowszych preferencji użytkownika. RustyGroups i PecoFence w `reference/` są punktami odniesienia. Pierwsze zgłoszenie użytkownika mówi tylko, że jego zachowanie mu nie odpowiada. Szczegóły UX ustal z użytkownikiem, gdy stają się potrzebne.

- Trzymaj logikę układu i członkostwa stref oddzielnie od okien, OLE i wywołań Win32. Uzasadniaj warunki bezpieczeństwa w blokach `unsafe` i dobieraj funkcje crate'a `windows` do używanych API.
- Uruchamiaj eksperymenty z oknami i plikami na profilu testowym oraz z danymi w katalogu testowym. Zmiany atrybutów, rejestru, autostartu i uprawnień wspólnego pulpitu wymagają decyzji produktowej oraz odwracalnego działania przed włączeniem ich dla prawdziwego pulpitu.
- Oddziel zwykłe grupowanie ikon od działań zmieniających położenie plików. Uzgodnij zachowanie przeciągania dla obu typów stref.
- Po zmianach sprawdź `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` oraz `cargo test --locked`. Zmiany integracji pulpitu sprawdź też na Windows.
- Jeśli przenosisz fragment upstreamu, zachowaj powiązane informacje licencyjne i autorstwo. Ścieżki do materiałów i propozycje narzędzi są w `SKILLS.md`.
