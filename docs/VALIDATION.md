# Validierung des ersten FLAREMP-Projektstands

## Lokal ausgeführt

Umgebung: Linux, Rust/Cargo 1.85.1, ohne externe Rust-Abhängigkeiten.

| Prüfung | Ergebnis |
| --- | --- |
| `cargo fmt --all -- --check` | Erfolgreich |
| `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | Erfolgreich, keine Warnungen |
| `cargo test --workspace --locked --offline` | 33 Tests erfolgreich |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --offline` | Erfolgreich |
| `python3 scripts/smoke.py` | Ein Server und zwei unabhängige Client-Prozesse erfolgreich |

Die 33 Tests verteilen sich auf 15 Core-Tests, acht Codec-Tests, drei Tests der
Netzwerkgrenzen und sieben Integrationstests mit echten Loopback-Verbindungen.
Die Tests decken unter anderem ungültige/stale Eingaben, Kapazitätsfreigabe,
Dimensionsgrenzen, Interest-Hysterese, Frame-Fragmentierung, falsche Versionen,
Disconnect, sofortigen Entzug einer abgelehnten Session und absolute Lesefristen ab.

Im Prozess-Smoke-Test bestätigt der Server für beide Clients 45 Eingaben. Beide
beobachten gleichzeitig zwei Entities. Die serverseitig berechneten Endpositionen
liegen bei `x=12.000` und `x=-8.000`. Der Runner prüft eigene IDs, Eingabebestätigung,
gegenseitige Sichtbarkeit und Bewegung gegen das erwartete Geschwindigkeitslimit.
Die konkrete Server-Ticknummer hängt vom Prozessstart ab und ist kein Sollwert.

## Aussagegrenzen

Das belegt den lokalen Entwicklungsablauf mit einfachen Punkt-Entities. Es ist
kein Test von GTA VI, einer grafischen Spielwelt, Fahrzeugphysik, Internetbetrieb
oder 128 realen Spielern. Der Core-Test mit 128 logischen Spielern prüft
Korrektheit und liefert keine Leistungsmessung.

GitHub Actions wiederholt die Prüfungen für Linux und Windows. Die Ergebnisse
des jeweiligen Commit-Checks sind für diese Runner maßgeblich; die Tabelle oben
beschreibt die tatsächlich ausgeführte lokale Linux-Validierung.
