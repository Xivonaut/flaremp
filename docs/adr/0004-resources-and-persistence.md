# ADR 0004 — Ressourcen, Persistenz und Erweiterungsgrenzen

**Status:** Architekturvertrag akzeptiert. Runtime und Persistenz sind noch
nicht implementiert.

## Problem und Alternativen

Fremde Gameplay-Scripts und langsame Datenbanken dürfen die Welt nicht anhalten.
Geld, Inventar und Besitz müssen Wiederholung und Abbruch ohne doppelte oder
verlorene Transaktion überstehen.

Direkte Welt-/Datenbankzugriffe aus jedem Script würden Grenzen verwischen.
Ein Microservice je Funktion würde früh zusätzliche Zustellungsprobleme erzeugen.
Gewählt werden versionierte APIs, kontrollierte Commands und begrenzte Isolation.

## Ressourcenvertrag

Der Core bleibt zunächst ein modularer Monolith. Logische Module sind nicht
automatisch Prozesse. Ressourcen schreiben keine internen Entities direkt,
sondern senden Commands über eine versionierte API. Handles enthalten genügend
Generation-/Weltinformation, um nach Reload oder Weltwechsel ungültig zu werden.

Ein Manifest beschreibt Abhängigkeiten, API-Version und erlaubte Fähigkeiten.
Jede Resource erhält CPU-/Speicherbudgets und einen Lifecycle. Fremder Code braucht
unterbrechbare Isolation, etwa einen geeigneten Sandbox-Prozess oder eine
evaluierte WASM-Runtime. Die konkrete Runtime folgt in einer eigenen ADR.
Ein JavaScript-Kontext allein gilt nicht als ausreichende Sicherheitsgrenze.

Stopp muss Events, Timer, Tasks und Handles freigeben. Hot Reload darf alte
Callbacks nicht mit neuen Zuständen mischen. Ausstehende Commands benötigen
deshalb eine Generation oder eine dokumentierte Weiterführung.

## Persistenzvertrag

Die Live-Welt bleibt im RAM. Kritische Geschäftsaktionen werden außerhalb des
Ticks asynchron und transaktional persistiert. Client-Disconnect ist kein
Rollback-Befehl für einen bestätigten Commit.

Ein kritischer Command erhält eine eindeutige fachliche Operation-ID. Wiederholung
gibt dasselbe Ergebnis zurück. Geldbelastung und Besitzwechsel werden gemeinsam
wirksam. Eine Outbox kann erforderliche Folgewirkungen im selben Commit festhalten.
Zustellung bleibt wiederholbar; Empfänger müssen ebenfalls idempotent sein.

Der Welt-Tick verarbeitet später ein korreliertes Ergebnis und prüft dessen
Gültigkeit für Welt, Session und Resource-Generation. Das Ergebnis bleibt auch
ohne verbundenen Spieler abrufbar und wird nicht automatisch erneut ausgeführt.

## Konsequenzen

- Typisierung ersetzt keine Rechteprüfung.
- Isolation wird anhand konkreter Vertrauensgrenzen ausgewählt.
- Asynchrone Ergebnisse benötigen explizite Zwischenzustände und Recovery.
- PostgreSQL und Symfony bleiben spätere Kandidaten; der Core hängt nicht davon ab.
- Datenbankconstraints und Wiederholungsregeln sichern Transaktionen. Allgemeine
  Exactly-once-Zustellung wird nicht behauptet.

## Abnahmekriterien für die spätere Umsetzung

- Endlosschleife oder Speicherlimit beendet die betroffene Resource kontrolliert.
- Reload hinterlässt keine Timer oder Schreibhandles der alten Generation.
- Derselbe Kauf verändert Geld und Besitz einmal.
- Crash nach Commit und vor Antwort liefert später das vorhandene Ergebnis.
- Langsame Datenbank oder Resource erzeugt keinen blockierenden Welt-Tick.
- Ressourcen erreichen Dateien, Netzwerkziele und Admin-APIs nur mit Berechtigung.
