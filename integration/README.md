# Test menu w RustyFiles

Poprawkę przygotowano dla rewizji `4954e13e36f225ff53e177824320cee0c21837e3` RustyFiles. Korzysta ona z wbudowanego mechanizmu uruchamiania dodatków, który przekazuje RustyFences ścieżkę do `look.json`, język i motyw. [Licencja RustyFiles](RustyFiles-LICENSE.txt).

Na testowym profilu Windows, w PowerShellu otwartym w katalogu RustyFences, zbuduj dodatek i przygotuj profil RustyFiles:

```powershell
cargo build --locked --release
$patch = (Resolve-Path .\integration\rustyfiles-create-fence.patch).Path
$exe = (Resolve-Path .\target\release\rustyfences.exe).Path
$env:RUSTYFILES_CONFIG_DIR = Join-Path ([IO.Path]::GetTempPath()) "RustyFences-$([guid]::NewGuid())"
$env:RUSTYFILES_MULTI_INSTANCE = '1'
$addon = Join-Path $env:RUSTYFILES_CONFIG_DIR 'addons\rustyfences'
New-Item -ItemType Directory -Path (Join-Path $addon '0.1.0') -Force | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $addon '0.1.0\rustyfences.exe')
'{"version":"0.1.0","exe":"rustyfences.exe"}' |
    Set-Content -LiteralPath (Join-Path $addon 'installed.json') -Encoding utf8NoBOM
```

W osobnym klonie RustyFiles użyj tej rewizji i zastosuj poprawkę.

```powershell
git checkout --detach 4954e13e36f225ff53e177824320cee0c21837e3
git apply --check $patch
git apply $patch
cargo run --locked -p rf-app --bin rustyfiles
```

Włącz pulpit RustyFiles w testowym profilu. Kliknij prawym przyciskiem puste miejsce, wybierz **Create fence** i sprawdź pozycję strefy. Włącz klasyczne menu w ustawieniach i powtórz próbę. W profilu bez pliku `installed.json` menu powinno pominąć tę pozycję. Zasobnik RustyFences i `--draw-fence` działają także z publicznym, niezmodyfikowanym wydaniem RustyFiles.
