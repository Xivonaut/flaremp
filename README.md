# FLAREMP

**Ein eigenständiges Multiplayer-Framework mit einem engineunabhängigen Rust-Core.**

FLAREMP soll langfristig selbst betreibbare Server, eigene Spielmodi und eine
versionierte Entwickler-API ermöglichen. Der erste Entwicklungsstand konzentriert
sich auf überprüfbare Spielerverwaltung, serverseitige Bewegung und Replikation.
Eine spätere GTA-VI-Anbindung ist ein eigenes Integrationsprojekt. Dieser Stand
enthält keinen GTA-Client und keine proprietären Spieldateien.

## Was dieser Stand bereitstellt

| Baustein | Umfang |
| --- | --- |
| `flaremp-core` | Single-Writer-Welt, 30-Hz-Simulationsschritte, begrenzte Sessions und validierte Bewegung |
| Spieler-Lifecycle | Getrennte interne Account-, Session- und Entity-Identitäten; kontrollierter Aufbau und Cleanup |
| Replikation | Vollständige Snapshots relevanter Entities, Dimensionsfilter und räumliche Hysterese |
| `flaremp-protocol` | Versionierte binäre Nachrichten, begrenzte Framegrößen und strikte Dekodierung |
| `flaremp-net` | Eigenständiger Server und Headless-Client mit lokalem TCP-Entwicklungstransport |
| `flaremp-sim` | Reproduzierbares In-Process-Beispiel mit zwei logischen Spielern |
| Qualität | Core-, Protokoll- und Netzwerktests sowie ein Smoke-Test mit getrennten Prozessen |

Die lokalen Verbindungen erhalten vom Server vergebene Gastidentitäten.
Account-Login, Verschlüsselung, Reconnect, persistente Charaktere, Ressourcen-SDK,
Fahrzeugphysik und eine grafische Spielwelt gehören zu späteren Meilensteinen.
Der TCP-Testtransport legt den späteren Echtzeittransport nicht fest.

## Voraussetzungen

- Rust **1.85 oder neuer**, einschließlich Cargo.
- `rustfmt` und Clippy für die Entwicklungsprüfungen.
- Python 3 für den Smoke-Test.

Die aktuellen Rust-Crates verwenden nur die Standardbibliothek und lokale
Workspace-Abhängigkeiten. `Cargo.lock` gehört zum Repository.

## Schnellstart

### 1. Bauen und prüfen

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

### 2. Lokalen Server starten

In einem Terminal:

```sh
cargo run -p flaremp-net --bin flaremp-server -- 127.0.0.1:7777
```

In zwei weiteren Terminals jeweils:

```sh
cargo run -p flaremp-net --bin flaremp-client -- 127.0.0.1:7777 90
```

Die letzte Zahl begrenzt den Testlauf des Clients. Der Server vergibt Spielfiguren,
empfängt Bewegungsrichtungen und liefert Snapshots der gemeinsamen Welt. Beide
Clients sollten sich zeitlich überlappend verbinden. Der automatisierte Smoke-Test
übernimmt diese Koordination:

```sh
python3 scripts/smoke.py
```

Andere Rechner können sich mit diesem Entwicklungstransport nicht verbinden:
Der Server akzeptiert ausschließlich Loopback-Adressen. Ein öffentlicher
Testbetrieb ist ein eigener, noch offener Meilenstein.

### 3. Core ohne Netzwerk ausführen

```sh
cargo run -p flaremp-sim
```

Dieses Beispiel bewegt zwei logische Spieler in einer gemeinsamen Welt und gibt
ihre Snapshots aus. Es prüft keine reale Netzwerkverbindung.

## Architektur

```mermaid
flowchart TD
    A["Headless-Clients"] --> B["Loopback-TCP und Frame-Parser"]
    B --> C["Connection-Lifecycle und Session-Bindung"]
    C --> D["World: genau ein schreibender Besitzer"]
    D --> E["Validierte Eingaben und Bewegung"]
    E --> F["Dimensionsfilter und Interest Management"]
    F --> G["Vollständige Snapshots"]
    G --> B
    H["In-Process-Simulator"] --> D
```

Netzwerkcode verändert den Core über dessen öffentliche Methoden. Ein Client
sendet keine frei wählbare Session-ID, keine Zielposition und keinen Entity-Spawn.
Der Server verbindet die physische Verbindung mit einer internen Session.

Die wichtigsten Regeln:

- **Ein Schreiber pro Welt:** Externe I/O gehört nicht in den Simulationsschritt.
- **Begrenzte Arbeit:** Sessions, Eingabepuffer und Netzwerkframes haben Grenzen.
- **Eingaben statt Ergebnisbehauptungen:** Der Client sendet eine Richtung; der
  Server berechnet maximal acht Welteinheiten Bewegung pro Sekunde.
- **Definierter Lifecycle:** Disconnect wird bereinigt. Entity-IDs werden innerhalb
  einer Weltinstanz nicht wiederverwendet.
- **Serverseitige Relevanz:** Dimensionen teilen keine Entities. Ein Entity tritt
  bei 100 Welteinheiten in den Sichtbereich ein und verlässt ihn jenseits von 120.
- **Überprüfbarer Zustand:** Ein Vollsnapshot ersetzt den sichtbaren Zustand.
  Ein- und Austrittslisten sind keine verlusttolerante Delta-Replikation.

Die Entscheidungen und ihre Konsequenzen stehen in den
[Architecture Decision Records](docs/adr/README.md). Nachrichtentypen, Feldreihenfolge
und Framegrenzen sind im [Protokollvertrag](crates/protocol/WIRE.md) dokumentiert.

## Grenzen und nächster Schritt

Die Standardgrenze von 128 Sessions ist eine Codegrenze, keine gemessene Zusage
für 128 reale Spieler. Interest Queries scannen derzeit die vorhandenen Entities.
Snapshots übertragen den vollständigen relevanten Zustand. Das Beispiel bewegt
einfache Punkte und simuliert keine Kollisionen, NPCs oder Fahrzeuginteraktionen.

Als Nächstes folgen ein räumlicher Index, messbare Netzwerkprofile und
verlusttolerante Replikation. Authentifizierung und ein verschlüsselter
Echtzeittransport müssen vor einem öffentlichen Testbetrieb hinzukommen. Ein
Engine-Adapter erhält ausdrücklich ausgehandelte Fähigkeiten; identische oder
zurückspulbare Physik wird nicht vorausgesetzt.

Siehe [Roadmap und Abnahmekriterien](ROADMAP.md),
[Sicherheitsgrenzen](SECURITY.md) und [Entwicklungsregeln](AGENTS.md).

## Projektstatus

Früher Entwicklungsstand. Für den Prüfstatus ist der zum jeweiligen Commit
gehörende CI-Lauf maßgeblich. Architekturziele sind keine bereits implementierten
Funktionen. Eine Veröffentlichungslizenz ist noch nicht festgelegt.
