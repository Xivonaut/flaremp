# FLAREMP — Roadmap und Abnahmekriterien

Die Reihenfolge folgt technischen Abhängigkeiten. Zeitangaben und ungemessene
Kapazitätsversprechen werden nicht vorgegeben. Jeder Meilenstein braucht Tests,
definiertes Fehlerverhalten und einen nachvollziehbaren Prüfstatus.

## M0 — Überprüfbare Grundlage

**Umfang des ersten Projektstands:**

- Engineunabhängiger Rust-Core mit einem schreibenden Besitzer.
- 30-Hz-Simulation und serverseitig begrenzte Testbewegung.
- Getrennte interne Account-, Session- und Entity-Identitäten.
- Begrenzte Sessions, neueste Eingabe pro Tick und Disconnect-Cleanup.
- Dimensionsfilter, Interest-Hysterese und vollständige Snapshots.
- Versioniertes Protokoll und eigenständige lokale TCP-Testclients.
- Automatisierte Tests und CI.

**Abnahme:** Zwei echte Clientverbindungen sehen denselben serverseitigen
Weltzustand. Eingabefluten erhöhen die Bewegung pro Tick nicht. Ungültige Vektoren
werden abgewiesen. Dimensionen bleiben isoliert. Disconnect entfernt die Entity
und gibt Kapazität frei. Fehlerhafte Frames führen nicht zu unbegrenzten
Allokationen. Der Prozess-Smoke-Test läuft automatisiert.

M0 ist keine Freigabe für einen öffentlichen Server.

## M1 — Replikation und messbare Netzwerkeigenschaften

**Abhängigkeit:** M0 mit nachgewiesenen Tests.

- Transport und Serialisierung evaluieren; GameNetworkingSockets und FlatBuffers
  bleiben Kandidaten, bis konkrete Benchmarks und Anforderungen die Wahl begründen.
- Räumlichen Index einführen; Dimensionsgrenzen und Hysterese bleiben unverändert.
- Welt-Epoche plus Entity-ID für eindeutige Referenzen über Neustarts hinweg.
- Bestätigte Snapshot-Baselines, versionierte Spawns/Despawns und Delta-Replikation.
- Vollzustand als begrenzter Wiederherstellungspfad bei fehlender Baseline.
- Nachrichtenklassen, Bandbreitenbudgets und Priorisierung pro Verbindung.
- Latenz, Jitter, Verlust, Duplikate und Umordnung reproduzierbar simulieren.
- Snapshot-Interpolation mit begrenzter Extrapolation im Testclient.

**Abnahme:** Baseline-Verlust, verspäteter Despawn und neue Verbindungen erzeugen
keine Phantom-Entities. Langsame Empfänger verursachen keinen unbegrenzten
Speicherverbrauch. Datenrate, Warteschlangen, Resyncs und Tick-Laufzeit werden
zusammen gemessen.

## M2 — Öffentlicher Betrieb und Player-Lifecycle

**Abhängigkeit:** M1; Sicherheitsgrenzen müssen vor einem externen Listener stehen.

- Verschlüsselter Transport und authentifizierte, serverseitig gebundene Sessions.
- Zustandsmaschine für Aushandlung, Laden, Spawn, aktiv, getrennt und Reconnect.
- Kurzlebige Verbindungstickets, Replay-Schutz und Regeln für doppelte Logins.
- Reconnect-Fenster mit kontrollierter Zustandsübernahme.
- Handshake-, Download-, Eingabe- und Ausgabebudgets.
- Konfigurationsvalidierung, Shutdown und Betriebstelemetrie.

**Abnahme:** Abgelaufene Tickets, zweite Logins, halbfertige Handshakes, Abbrüche
und Neustarts haben definierte Ergebnisse. Authentifizierung autorisiert keine
beliebige Entity-Aktion. Verwaltungs- und Spielerzugänge bleiben getrennt.

## M3 — Simulation und Engine-Vertrag

**Abhängigkeit:** Stabile Lifecycle-/Replikationsregeln und geeigneter Testadapter.

- Engine-Fähigkeiten aushandeln: Weltbereitschaft, Entity-Erzeugung, Eingaben,
  Bewegung, Animation und Korrekturen.
- Delegierte Fahrzeug-/NPC-Simulation mit Owner-Leases und Owner-Epochen.
- Definierte Übergabe, Timeout und Fallback.
- Prediction/Reconciliation nur für reproduzierbare Simulationsschritte;
  andernfalls definierte Korrekturen.
- Begrenzte Zustandshistorie für serverseitige Interaktionsprüfung.
- Population Director; gemeinsame NPCs von lokaler Dekoration trennen.

**Abnahme:** Owner-Wechsel während Verlust oder Disconnect ergeben höchstens
einen akzeptierten Owner. Teleport und Dimensionswechsel sind explizite
Übergänge. Client-Physik entscheidet nicht über Geld, Besitz oder Inventar.
Ein Testadapter erfüllt dieselben Verträge wie ein späterer Spieladapter.

## M4 — Ressourcen und persistentes Gameplay

**Abhängigkeit:** Versionierte Core- und Netzwerkverträge.

- Typisiertes SDK; Resource-Manifeste mit Abhängigkeiten und Berechtigungen.
- Unterbrechbare Ausführungsbudgets und echte Isolation für fremde Ressourcen.
- Start/Stopp/Reload mit Freigabe aller registrierten Handles und Aufgaben.
- Asynchrone Persistenz außerhalb des Welt-Ticks.
- Atomare Transaktionen und Idempotency Keys für Inventar, Geld und Besitz.
- Outbox und überprüfbare Recovery-Regeln für erforderliche Folgewirkungen.

**Abnahme:** Endlosschleifen oder Script-Abstürze blockieren keine ganze Welt.
Ein wiederholter Kauf wird einmal wirksam. Crash zwischen Commit und Antwort
verliert weder Besitz noch Inventar.

## M5 — Betreiber- und Entwicklerwerkzeuge

- Launcher, Serververzeichnis, signierte Updates und kompatible Rollbacks.
- Voice, Ingame-UI und modulare Starter-Spielmodi.
- Entity-Inspector, Profiler und datensparsame Fehleraufzeichnungen.
- Verwaltungsoberfläche und optionales Symfony-Backend.
- Dokumentierte Upgradepfade und reproduzierbare Releases.

Marketplace, Managed Hosting und eine größere RP-Basis folgen erst, wenn
Schnittstellen und Serverbetrieb ausreichend stabil sind.

## Separater GTA-VI-Integrationsmeilenstein

Voraussetzung ist eine geeignete, zulässige Integrationsmöglichkeit mit den
benötigten Engine-Fähigkeiten. Der Core wird unabhängig davon mit eigener
Simulation entwickelt. Geleakte Spieldateien sind keine Projektabhängigkeit.

## Gemeinsame Qualitätsschwellen

1. Zwei reale Clients zuerst; danach abgestufte Lastszenarien mit 32 und 128
   Verbindungen. In-Process-Tests ersetzen keinen Netzwerk-Lasttest.
2. Verteilte Spieler und dichte Interaktionsbereiche getrennt messen.
3. Jede Messung nennt Commit, Hardware, Entityzahl, Nachrichtenprofil und Dauer.
4. P50/P95/P99 der Tick-Laufzeit, Speicher, Bandbreite und Korrekturen gemeinsam
   betrachten. Niedrige Durchschnittswerte allein genügen nicht.
5. Mehrere eigenständige Welten vor nahtlosem Sharding einer Welt umsetzen.
6. Ein Meilenstein gilt nur mit ausgeführten, nachprüfbaren Ergebnissen als erreicht.
