# ADR 0002 — Lokaler Transport und Protokollgrenze

**Status:** Für den Entwicklungstransport akzeptiert. Der öffentliche
Echtzeittransport und seine Bibliotheken sind noch nicht ausgewählt.

## Problem und Alternativen

In-Process-Tests prüfen Weltzustände, aber keine Verbindungsabbrüche oder
Netzwerkframes. Ein vollständiger öffentlicher UDP-Stack würde schon zu Beginn
Authentifizierung, Schlüsselverwaltung und umfangreiche Fehlerbehandlung verlangen.

Gewählt wird ein lokaler TCP-Transport als ausführbare Referenz für Core und Codec.
Reine In-Process-Tests bleiben erhalten; die Produktionsentscheidung bleibt offen.

## Entscheidung

`flaremp-protocol` besitzt Nachrichtenvertrag und Frameprüfung. `flaremp-net`
besitzt Connection-Lifecycle und I/O. Der Core kennt weder Sockets noch Frames.
Server und Clients können getrennte Prozesse sein.

Der Listener akzeptiert ausschließlich Loopback-Adressen. Es gibt noch keine
Account-Authentifizierung oder Verschlüsselung. Eine gültige lokale Verbindung
erhält eine vom Server bestimmte Gastsession und Spawnposition. Ein Client wählt
kein Zielkonto, keine Session und keine zu steuernde Entity.

Nachrichten sind an zulässige Verbindungszustände gebunden. Version, Framegröße,
vollständige Felder und Werte werden geprüft. Ein kurzer Frame, unbekannter Typ
oder zusätzliche Bytes dürfen nicht als andere Nachricht interpretiert werden.

Lese-/Schreibpuffer, Arbeit pro Verbindung und Handshake-Dauer bleiben begrenzt.
Partielle Reads/Writes sind normale Zustände. Ein nicht lesender Peer darf keinen
unbegrenzten Ausgangspuffer verursachen. Fehlerhafte Verbindungen werden getrennt
und ihre Weltressourcen bereinigt.

## Konsequenzen

- Lokale Tests brauchen keine externen Rust-Bibliotheken.
- TCP-Tests belegen keine Eignung für verlustbehafteten Echtzeitverkehr.
- Das manuelle binäre Format ist ein versionierter Prototyp, keine langfristige
  Entscheidung gegen FlatBuffers oder andere evaluierte Serialisierung.
- Tickets, Verschlüsselung, Replay-Schutz und zuverlässige/unzuverlässige
  Nachrichtenklassen bleiben ein eigener Meilenstein.
- Der spätere Transport darf keine Socketdetails in den Core ziehen.

## Abnahmekriterien

- Nicht lokale Bind-Adressen werden abgewiesen.
- Zwei unabhängige Verbindungen erhalten eigene Figuren und gegenseitige Zustände.
- Ungültige Version, Framegröße und Nachrichtenform haben definierte Ergebnisse.
- Fragmentierung und mehrere Frames pro Read verändern keinen Nachrichteninhalt.
- Disconnect entfernt die Entity, auch ohne explizite Abschiedsnachricht.
- Halbfertige oder langsame Verbindungen verbrauchen begrenzte Ressourcen.

## Entscheidung vor öffentlichem Betrieb

GameNetworkingSockets bleibt ein Kandidat. Die Wahl folgt Tests für
Verschlüsselung, Identität, zuverlässige Ereignisse, aktuelle Bewegungszustände,
Bandbreitensteuerung, Plattformen und Fehlerdiagnose. Ein Transportwechsel allein
erfüllt die Anforderungen aus `SECURITY.md` nicht.
