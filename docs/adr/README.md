# Architecture Decision Records

Ein akzeptierter Architekturvertrag ist nicht automatisch eine implementierte
Funktion. Die Dokumente unterscheiden aktuellen Stand und spätere Anforderungen.

| ADR | Entscheidung | Stand |
| --- | --- | --- |
| [0001](0001-core.md) | Single Writer, Player-Lifecycle und begrenzte Simulation | Core-Grundlage implementiert |
| [0002](0002-development-transport.md) | Lokaler Transport und Produktionsgrenze | Testtransport implementiert; öffentlicher Transport offen |
| [0003](0003-replication-and-authority.md) | Vollsnapshots und spätere Simulationsdelegation | Vollsnapshots implementiert; Delta-/Owner-Verträge festgelegt |
| [0004](0004-resources-and-persistence.md) | Ressourcenisolierung und transaktionale Persistenz | Vertrag festgelegt; Umsetzung später |

Ersetzte Entscheidungen behalten ihren Verlauf und verlinken den Nachfolger.
Technische Zusagen benötigen ein konkretes Test- oder Messverfahren.
