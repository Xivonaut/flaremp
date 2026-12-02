# FLAREMP: Serverbetreiber-Fakten — Arbeitsnotiz, 2026-12-01

## Präzisierung, 2026-12-02

Die untenstehende Arbeitsnotiz beschreibt den damaligen Stand des Spielserver-Cores.
Der spätere öffentliche Identitätsdienst bietet Website-Konten und direkte
Registrierung ohne E-Mail-Bestätigung; seine gesonderte Abnahme ist in
`website/status.json` unter `publicIdentityObservation` revisionsgepinnt.
Das ist keine authentifizierte Spielsession. Deshalb grenzt die aktuelle
Besucher-Copy ausdrücklich **Spielsession-Authentifizierung und verschlüsseltes
Spielnetzwerk** als weiterhin offen von den Website-Konten ab. Die historischen
Quellenangaben der Notiz bleiben unverändert.

Nur lesend recherchiert; keine Produkt-, Core-, Status- oder Motiondateien geändert. Keine Veröffentlichung. Quellen zuletzt am **2026-12-01 um 20:18 UTC** erneut geprüft.

## Geprüfter aktueller Stand

- Remote `main`: **`41e33ea161cfed7dda8c2fd0c19c640fd097502d`**, unverändert bei der Schlussprüfung. Website-/Web-Ops-Änderung, kein neuer Core-Release.
- [PR #14](https://github.com/Xivonaut/flaremp/pull/14): **offen, Draft, nicht gemergt**; Branch `foundation/single-world-256-history`, Head **`8ef4fe230cb578de9c5b322c2977884ffc951553`**.
- [Exakter PR-Lauf 46653206272](https://github.com/Xivonaut/flaremp/actions/runs/46653206272): `completed/success`, Head identisch; **4/4** native/Node-Jobs auf Linux/Windows erfolgreich. Das ist Test-/Build-Evidenz, keine Produktions- oder Releasefreigabe.
- [PR #13](https://github.com/Xivonaut/flaremp/pull/13): tatsächlich gemergt; Head `26a6110251c3669f9cdf356f37036131248b3df4`, Merge `b1c1d7bac486944bbbd79e1c5d329d2c6e3befa3`.
- GitHub-Releases-Abfrage beim aktuellen privaten Repository: **leere Liste**. Die gespeicherten Statusdaten sagen weiterhin ausdrücklich „release not available“.
- `website/status.json` auf diesem main: Blob `c338e2430f28e83ace2bc701b853bfb9659509fb`; `updated=2026-12-01T08:37:38Z`, ältere Archivbasis `coreCommit=3aa43f3…`; **neuere** `latestCoreObservation.observedAt=2026-12-01T14:30:09Z` zeigt bereits PR14/`8ef4fe2…`. Diese zwei Zeitebenen nicht vermischen.

## Direkt nutzbare kurze englische Copy

Geeigneter Bereichstitel: **For server operators**. Einleitung: **Development targets and locally tested foundations. Public server releases are not available yet.**

| Punkt | Kurze englische Copy | Strenge Einordnung | Exakte Quellen |
| --- | --- | --- | --- |
| Linux / Windows | **Linux-first hosting.** Linux x86_64 is the dedicated-server target, with a Windows client planned. Internal test builds run on both platforms. | Plattformziel + belegte interne native Builds; kein unterstütztes Produktions-Serverpaket oder fertiger Windows-Spielclient. | [main ROADMAP M02/M07](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L10-L15), [native CI-Matrix](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/.github/workflows/ci.yml#L62-L100), exakter PR14-Lauf oben. |
| Autorität / Netzwerk | **Server-owned world state.** The local core keeps world state and accepted commands under server control. Production authentication and encrypted networking remain pending. | Lokaler Core implementiert/getestet; kein Anti-Cheat- oder produktives Sicherheitsversprechen. Der aktuelle Host hat keinen externen Netzwerklistener. | [Security boundary](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/SECURITY.md#L3-L13), [Single writer / Ownership](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/architecture.md#L26-L44). |
| Sprachen / Erweiterungen | **TypeScript-first extensions.** A TypeScript-first SDK for gamemodes, server plugins and client UI is planned. Today's tools generate local test data. | Öffentlicher Runtime-/Plugin-SDK geplant. Vorhandenes internes TypeScript-Authoring ist Daten-/Metadatenwerkzeug; der Server führt derzeit kein TypeScript/JavaScript aus. C#/Lua sind nur spätere Kandidaten. | [SDK: Abgrenzung und Sprachrichtung](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/sdk.md#L1-L7), [öffentliche Package-Gates](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L657-L664). |
| Speichern / Wiederanlauf | **Checkpoint recovery.** Local file checkpoints and explicit world/character recovery are tested. Database persistence and live failover remain planned. | Lokale Datei-Checkpoints und expliziter Offline-Neustart belegt; optionale Hintergrundpublikation, kein Disk-I/O im Simulations-Tick. Keine Zusage für transaktionale Spielerökonomie, verlustfreien Crash oder automatische Live-Recovery. | [Checkpoint-Betrieb](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/checkpoints.md#L1-L42), [World/Character und Hintergrundspeicherung](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/checkpoints.md#L50-L70), [M06](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L14). |
| Trennung / Instanzen | **Separate world visibility.** Dimensions already separate local visibility. Automatic instances, live region handover and operating-system-level plugin isolation are still planned. | Dimensionsfilter lokal belegt. Vollständiger Instanz-Lebenszyklus, verteiltes Mesh und echte CPU/RAM/Netzwerkisolation sind nicht erreicht. Berechtigungen/Fuel/logische Speichergrenzen sind kein OS-Sandboxbeweis. | [Dimensionsvertrag](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/architecture.md#L34-L40), [M06/M08/M12](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L14-L20), [lokale Resource-Grenzen](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/resources.md#L54-L75). |
| Betrieb / Monitoring | **Operational visibility.** Local command-line/JSON diagnostics exist for testing. Server provisioning and a live graphical CPU/RAM/network profiler remain planned. | Lokale Diagnosevorläufer vorhanden; kein fertiges Hostingpanel, keine öffentliche Provisionierung, kein produktives Monitoringangebot. Das existierende atomare Website-Deployment ist ausschließlich Website-Infrastruktur. | [M10/M11](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L18-L19), [Packaging/Runbooks noch Gate](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L655), [Web-Deployment separat](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ops/flaremp-web/README.md#L1-L16). |
| Größenplanung / Zugang | **Sizing and access.** Production player capacity and minimum hardware are not established. Public client/server downloads are not available. | Produktionskapazität/Hardwarebedarf unbekannt bzw. unvalidiert; veröffentlichte Downloads fehlen. Keine Slots-, RAM-, Preis- oder Releasezusage. | [Kapazitäts-/Hardware-/Freigabegates](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/ROADMAP.md#L639-L655), [akzeptierter endlicher 256-Client-Test, keine nachhaltige Kapazität](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/docs/verification.md#L588), [gespeicherte aktuelle Beobachtung](https://github.com/Xivonaut/flaremp/blob/41e33ea161cfed7dda8c2fd0c19c640fd097502d/website/status.json), leere Releases-Abfrage oben. |

## Was bewusst nicht in die kurze Produktcopy gehört

- **256** bezeichnet die akzeptierte endliche lokale Stufe eines synthetischen Testweltszenarios mit 10.000 Entitäten, keine nachhaltige Anzahl echter Spieler. Default bleibt 128; explizite lokale Konfiguration kann bis 256 zulassen. Das ist ein API-/Fixturelimit, keine Produktions-Slotempfehlung.
- Der frühere **1.024-Client-Test** verteilt die Last auf **acht unabhängige Welten**. Er beweist keinen gemeinsamen 1.024-Spieler-Server.
- Eine gemeinsame Welt mit **512 / mindestens 1.000** aktiven Spielern sowie 72-Stunden-/physische Transport-/Full-Stack-Abnahme sind weiter offen. Die letzte längere PR14-Kontrolle enthält Deadline-Verfehlungen und wechselhafte Timingresultate. Kein „Optimierung fertig“, kein stabiler Speedup.
- **32 GiB RAM, 8–16 physische Kerne und 1 Gbit/s** stehen als Engineeringbudget für ein künftiges Ziel in ROADMAP Zeile 649; **nicht** als validierte Mindesthardware. 16 GiB ist lediglich ein Stretch-Ziel. Für öffentliche Serverwahl besser nur „requirements not established“ nennen.
- Echtzeit-Sprachchat, fertiger Launcher, echter Gameadapter, PostgreSQL/Redis-Management, autonome Instanzprovisionierung und ein öffentlicher Plugin-Marktplatz dürfen nicht als verfügbar dargestellt werden.
- Website-HTTPS/Atomic-Deploy/Monitoring ist real und separat dokumentiert. Daraus folgt keine entsprechende Spielserver-Deploy- oder Betriebsfähigkeit.

## Quellenstand / bekannte Dokumentationsverschiebung

`main/ROADMAP.md` und `main/docs/verification.md` nennen ADR-154 an einzelnen Stellen noch „CI required/code“, obwohl PR13 nachweislich gemergt ist. Die neuere PR14-Branch-Dokumentation und `latestCoreObservation` tragen die Post-Merge-Evidenz. Für „PR13 gemergt“ deshalb PR13-Metadaten verwenden; keine pauschale Aktualität des gesamten Archivs unterstellen. M15s ältere „no public deployment“-Formulierung beschreibt nicht den inzwischen autorisierten Betrieb der Projektwebsite; hierfür gilt die eigene Web-Ops-Dokumentation.

Wichtige Blob-SHAs zur Nachprüfung: main ROADMAP `5486cf870d834031ce2a5661f454d8013cce4321`; main verification `e57e494f11b55644408a42d0856b2536a986ba1a`; SDK `1badfd8c7d56826b9fdcc88ccb73804066506b91`; Resources `f2b0266c2f051103c4044c8bb8c9302d9bc5ba1d`; Checkpoints `06c1fac825227869b0aeb0a15f3b7b555e6f7155`; Architecture `d19bfce612405b877f0dbf0c9f71f54ddc0f5820`; Security `776221ab58e161541040d136e42e172ec8c68159`; CI workflow `c9da5e6bacf515ddb3fddf6559af236b4ab6a969`; PR14 ROADMAP `0f20f816365ac0e23e4abb62d254b9da13193265`; PR14 verification `5a386d50b77d761485bc44c0420c36eeadc3c9f8`.


## Integration vor Veröffentlichung

Die auf der Startseite unmittelbar vor Access ergänzte Fassung umfasst sieben
semantische Definitionszeilen mit insgesamt **154 Wörtern**, einschließlich
Titel, Intro und Statuskennzeichnungen. Desktop nutzt zwei Textspalten, Mobil
eine. Die Kennzeichnungen lauten `Local foundation`, `Planned` und
`Not established`; es gibt keine Slots-/Hardware-/Preisversprechen, Grafiken
oder simulierte Angebotsaktionen. Der vorhandene Markup-Vertrag prüft Umfang,
Statuszuordnung, Platzierung und wesentliche Verfügbarkeitsabgrenzungen.


## Öffentliche Entwicklung bestätigt

GitHub-Repositorymetadaten wurden am **2026-12-01T20:28:05.320Z** über
`https://api.github.com/repos/Xivonaut/flaremp` erneut gelesen:
`private=false`, `visibility=public`, `html_url=https://github.com/Xivonaut/flaremp`.
Die aktuelle Website benennt deshalb öffentliche Entwicklung und verlinkt den
öffentlichen Quellcode. Daraus wird keine Lizenz-, Open-Source-, Download- oder
Produktionsfreigabe abgeleitet. Historische JSON-Evidenz bleibt unverändert.
Der parallele Public-Copy-Commit `98b74b080e50da85bc1c88f7861d8d4dd4c37def`
wurde semantisch erhalten, einschließlich Footertext, Regressionschecks und
chronologischem README-Eintrag.
