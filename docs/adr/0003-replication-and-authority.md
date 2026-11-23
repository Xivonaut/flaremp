# ADR 0003 — Replikation und delegierte Simulation

**Status:** Vollsnapshots und Interest-Hysterese umgesetzt. Delta-Replikation und
Owner-Leases sind akzeptierte Anforderungen für spätere Arbeit.

## Problem und Alternativen

Nicht jeder Client soll jede Entity sehen. Streaming, Verlust, Entity-Löschung
und Owner-Wechsel dürfen keine widersprüchlichen Zustände erzeugen.
Spätere Spielphysik kann von Engine-Fähigkeiten abhängen, die dem Server fehlen.

Alle Entities an alle Clients zu senden verletzt Relevanz- und Isolationsgrenzen.
Unbestätigte Änderungsereignisse sparen Daten, besitzen aber keine gesicherte
Baseline. Gewählt werden zunächst vollständige relevante Snapshots.

## Heutige Replikation

Der Server filtert nach Dimension und räumlicher Relevanz. Neue Entities werden
innerhalb von 100 Welteinheiten aufgenommen. Bereits sichtbare Entities bleiben
bis 120 sichtbar. Diese Hysterese verhindert ständiges Ein-/Ausblenden an einer
einzelnen Grenze.

Jede Session hat eine eigene Sichtbarkeitsmenge. Snapshots enthalten Tick, eigene
Entity, zuletzt verarbeitete Eingabesequenz und sämtliche relevanten Entities.
Ein-/Austrittslisten beziehen sich auf die vorherige Snapshot-Abfrage; sie sind
keine eigenständig verlässlichen Lifecycle-Nachrichten. Empfänger rekonstruieren
den sichtbaren Zustand aus dem vollständigen Snapshot.

Die heutige Query scannt die Entities. Ein räumlicher Index darf ihr fachliches
Ergebnis nicht ändern. Mehr Entities erfordern eine erneute Prüfung von
Snapshotgröße, Framegrenze, CPU und Bandbreite.

## Vertrag für spätere Delta-Replikation

Eigene Snapshot-IDs und pro Empfänger bestätigte Baselines sind erforderlich.
Ein Delta bezieht sich nur auf einen nachweislich vorhandenen Empfängerzustand.
Fehlende Baselines lösen einen begrenzten Vollzustands-Resync aus.

Spawn, Despawn, Weltwechsel und Owner-Wechsel sind eigene Übergänge.
Welt-Epoche und Entity-Generation verhindern Änderungen einer neuen Entity durch
alte Nachrichten. Auch zuverlässige Lifecycle-Ereignisse brauchen begrenzte
Warteschlangen und ein definiertes Überlastergebnis.

Bandbreitenbudgets dürfen relevante Entities nicht dauerhaft verhungern lassen.
Ruhende Zustände können nach Bestätigung schlafen; Änderung oder neue Relevanz
aktiviert ihre Übertragung wieder.

## Vertrag für Simulationsdelegation

Der Server behält die Autorität über akzeptierte Zustände. Ein Client kann
Physik berechnen, wenn er eine serverseitig vergebene Lease mit Owner-Epoche
besitzt. Für eine Entity sind nur Meldungen des aktuellen Owners mit aktueller
Epoche gültig.

Eine Übergabe braucht Zustand, Zeitpunkt, Timeout und Fallback. Veraltete
Meldungen werden verworfen. Ein ruhendes Fahrzeug benötigt keinen aktiven Owner,
solange keine Interaktion erneute Simulation verlangt.

Physikzuständigkeit autorisiert keine Geld-, Besitz-, Inventar- oder
Schadensänderung. Plausibilitätsprüfung ist keine vollständige serverseitige
Physiksimulation. Diese Grenze bleibt im Engine-Vertrag sichtbar.

## Konsequenzen und Abnahme

Vollsnapshots sind einfach zu prüfen, benötigen aber mehr Daten. Dimensionen sind
Datenfilter, keine reine Darstellungseinstellung. Prediction/Reconciliation
verlangt reproduzierbare Simulationsschritte; andernfalls sind definierte
Korrekturen erforderlich.

Heute geprüft werden sollen gegenseitige Sichtbarkeit, Dimensionen, Hysterese,
Disconnect-Entfernung und selbstenthaltende Vollsnapshots.

Später müssen verlorene Baselines, verspätete Despawns, Owner-Wechsel während
Disconnect, Resync-Stürme und Bandbreitenknappheit ohne doppelte Autorität oder
unbegrenzte Puffer bleiben. Diese späteren Kriterien sind noch keine bestandenen Tests.
