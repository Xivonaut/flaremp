# Sicherheitsgrenzen von FLAREMP

## Aktueller Geltungsbereich

Dieser Entwicklungsstand enthält einen lokalen Netzwerkserver. Der Listener ist
auf Loopback-Adressen begrenzt. Der Transport hat noch keine Account-
Authentifizierung und keine TLS-Verschlüsselung. Er dient eigenen lokalen Tests.
Ein Tunnel, Proxy oder eine Portweiterleitung macht ihn nicht zu einem für fremde
Clients geeigneten Dienst.

Lokale Prozesse können Gastverbindungen öffnen und Testkapazität belegen.
Loopback ersetzt keine Prozess- oder Benutzerisolation. Vertrauliche Daten
gehören nicht in die Nachrichten dieses Testtransports.

## Vertrauensgrenzen

| Bereich | Regel |
| --- | --- |
| Netzwerkbytes | Framegröße, Nachrichtentyp, Version, Werte und Connection-Zustand prüfen |
| Verbindung | Besitzt genau die serverseitig gebundene Session; kein frei wählbares Ziel |
| Gastidentität | Vom Server vergebene Laufzeitidentität, kein verifizierter Account |
| Entity-ID | Weltinterne Referenz, kein Geheimnis und keine Berechtigung |
| Eingaben | Bewegungswunsch, keine verbindliche Positions- oder Schadensbehauptung |
| Snapshot | Serverzustand; Sichtbarkeit bleibt dimensionsabhängig |
| Ressourcen | Noch nicht vorhanden; später fremden Code separat isolieren |

Der Server entscheidet über Spawn und Zuordnung. Das Core-Limit begrenzt aktive
Sessions. Eine begrenzte Mailbox verhindert zusätzliche Bewegung durch mehrere
Eingaben pro Tick. Netzwerkpuffer und Bearbeitungsbudgets müssen zusätzlich
begrenzt bleiben: Eine Core-Mailbox allein verhindert keine Netzwerküberlastung.

## Vor öffentlichem Betrieb erforderlich

- Authentifizierung und verschlüsselter Transport mit Schlüssel-/Ticketverwaltung.
- Replay-Schutz und Bindung von Tickets an den vorgesehenen Connection-Lifecycle.
- Nachrichtenrechte pro Zustand, Rate Limits und globale Kapazitätsgrenzen.
- Schutz vor langsamen Sendern/Empfängern und begrenzte Warteschlangen.
- Prüfung von Eigentum, Rollen und Kontext jeder Gameplay-Aktion.
- Welt-Epochen oder vergleichbare Fencing-Werte gegen alte Nachrichten nach
  Neustart, Reconnect oder Owner-Wechsel.
- Getrennte Admin-Schnittstelle, minimale Rechte und keine Geheimnisse in Logs.
- Fehlerbehandlung, Shutdown, Recovery und getestete Upgradepfade.

Dies sind offene Anforderungen, keine bestandene Sicherheitsprüfung. Das Projekt
hat noch keine umfassende Anti-Cheat-Lösung. Geschwindigkeitsgrenzen im Testmodell
prüfen keine fremde Spielengine, Kollisionen oder Kampflogik.

## Daten und Abhängigkeiten

Keine Zugangsdaten, Signaturschlüssel, Produktionsdaten oder proprietären
Spieldateien einchecken. Die aktuellen Crates brauchen keine externen Rust-
Bibliotheken. Neue Abhängigkeiten anhand ihres Einsatzzwecks, Pflegezustands,
ihrer Lizenz und ihrer Vertrauensgrenze prüfen.

Eine künftig isolierte Resource darf nur erlaubte APIs verwenden. Ein
JavaScript-Kontext allein gilt nicht als Sicherheitsgrenze für fremden Code.
Kritische Persistenzvorgänge benötigen atomare Commit- und Wiederholungsregeln,
unabhängig davon, ob der Client verbunden bleibt.

## Probleme melden

Sicherheitsrelevante Fehler innerhalb des privaten Projekts an die Maintainer
melden. Reproduktion, betroffenen Commit und erwartetes Verhalten beschreiben.
Keine aktiven Zugangsdaten oder Nutzerdaten in Berichte aufnehmen. Ein öffentlicher
Meldekanal wird vor einer öffentlichen Veröffentlichung festgelegt.
