# Clear feature scenes and separate reference server · 2026-12-01

This pass starts from main `2366dfc1de1e66b14b294e92775974b4f9e3b976`.
It supersedes photographic object motion, walking clips, camera effects and
the two-photo Movement comparison on the public platform page. Those files
remain as historical source; the public index loads none of their entrypoints.
The original logo/favicon/hero, licensed footage and source credits, public
source wording, seven operator facts and saved status evidence are preserved.

## State and presentation contract

`showcase.js` keeps one state model for scene geometry, semantic HTML and live
captions. `index.html` contains complete first-state geometry and HTML without
JavaScript. The scene vocabulary reuses the archive's original sunset, city-grid,
relevance-node and separate-world direction, with isolated geometry/CSS and
unique IDs per feature. It imports no archive carousel or photo overrides.
The drawings are illustrative; they are not game rendering, telemetry, runtime
execution or capacity measurements. Essential labels remain readable HTML.

| Feature | Distinct visible state | Boundary |
| --- | --- | --- |
| Nearby objects | Nearby includes the centered pink player, van and barrier; Wider adds coupe and food truck. The crane stays outside. Geometry, 3/6 or 5/6 count and named lists agree. | Six illustrative objects, never a server/player capacity claim. |
| Movement | Prediction leads confirmation; correction returns a rejected estimate; smoothing removes a smaller display offset; interpolation sits between accepted snapshots; missing delivery keeps the display at its last received state while the accepted state is farther ahead. | One stylized street, separate display/accepted glyphs, three short semantic steps; no running network or graphical client. |
| Regions | A owns writes initially, while preparing B and after blocked handover. B owns writes only after the selected cutover; A then has no write permission. | Exactly one writer in every semantic and graphical outcome. Distributed live handover remains planned. |
| Groups | Public has Alex/Morgan/Sam, private has Riley/Taylor on the other stage, setup has no assigned members. | Names are illustrative. Local dimension visibility is distinct from planned automatic instance lifecycle. |
| Packages | Version/permission review, bounded local Start/Tick/Stop fixture, or a visibly unavailable public runtime. | Illustrative metadata; no package activation, fake loading or plugin execution by this page. |

Selection animations last 440–500 ms, with 55–70 ms staggering and a maximum
715 ms total. They are finite Web Animations over the already-correct state.
Repeated selection replays them. New selection cancels the previous generation;
a stale completion cannot remove the active generation's cancellation record.
Pause, reduced motion, Save Data and hidden tabs cancel animation and preserve
exactly the same complete static state. Native links own scrolling/history;
old feature and role fragments still reveal the right panel and retain choices.

The main page bundles only current CSS/JS plus its existing saved evidence and
original assets for offline review. Tests execute the generated inline script,
select every current state and verify zero runtime fetches. Old animation
modules, films and external asset requests are absent from this inline bundle.

## Platform and reference-server scope

FLAREMP is the multiplayer platform: client/server foundations and the planned
gamemode/server-plugin/client-plugin extension system. Creator examples are
`Custom gamemode` or `Sandbox`, with optional Inventory, Jobs and HUD examples.
They do not impose gameplay on every server.

The platform page now has only a compact `#reallife-story` teaser near Access.
Its relative `./reference-server.html` link works before subdomain DNS is ready.
The separate page has canonical `https://reallife.flaremp.net/`, independent
`reference-server.css` / `.js`, original brand/world art and three planned
Reallife themes. Jobs/trade, civic systems and home/weather belong only to that
reference server's own gamemode. Planned/no-public-access status is prominent;
no usable game connection address, launch date or playable release is claimed.
The existing main FAQ and FAQ schema agree on this separation.

This scope follows the pinned source contracts: [ROADMAP M09/M13](https://github.com/Xivonaut/flaremp/blob/2366dfc1de1e66b14b294e92775974b4f9e3b976/ROADMAP.md)
separates the SDK from the first official modular gamemode after infrastructure
acceptance; [SDK](https://github.com/Xivonaut/flaremp/blob/2366dfc1de1e66b14b294e92775974b4f9e3b976/docs/sdk.md)
distinguishes current data tools from a public runtime;
[SECURITY](https://github.com/Xivonaut/flaremp/blob/2366dfc1de1e66b14b294e92775974b4f9e3b976/SECURITY.md)
keeps the local host boundary explicit. Operator claims retain their separately
pinned evidence in `server-operator-facts.md`.

## Release and verification

The deployer requires and syntax-checks the reference page's files. HTTP health
checks them only when the served main index links to that page. Old motion
health branches remain conditional, so retained releases without the new page
or former motion entrypoints remain valid rollback targets. Vhost/DNS setup is
documented separately in `reference-server-hosting.md`; this UI change does not
mutate infrastructure or core code.

- `node --test website/check.mjs`: **198/198** after preserving concurrent
  account-center commit `0772574f96c000853cb497ccc6d308422d21301d`: **184**
  archive checks, **10** public scene checks and **4** account-center checks.
- Public checks cover every state through actual control bindings, geometry/HTML
  agreement, exactly one writer, membership/runtime boundaries, fragment history,
  no-JS defaults, finite replay/cancellation, quiet gates, licensed media seeking,
  reference-page controls/scope, FAQ/schema and actual offline inline execution.
- `python -m unittest discover -s ops/flaremp-web -p test_deploy.py -v`: **8/8**,
  including required/syntax rejection before switching and real retained-release
  rollback checks.
- Syntax checks cover the public scripts and deployer. Final desktop review
  confirmed changing geometry and authority states. Both platform and reference
  pages were checked at 390/320 px frame widths without horizontal overflow.

The parallel account center, its exact script/styles/tests, main navigation and
Access links, compact-navigation rule and private-preview link handling are
preserved. Existing source images, logo, favicon and status JSON are unchanged.

Temporary `_qa-*`, standalone proofs, private previews and prototype pages are
not release changes. No core, CI evidence, repository settings, server service
or automation is changed by this patch.
