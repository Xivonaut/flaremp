# FLAREMP public layout implementation · 2026-12-01

**Historical implementation record.** Its original layout is retained, but
subsequent photographic motion and two-photo comparisons have also been
superseded. The current feature state, stylized-scene and platform/reference-
server contracts are documented in `feature-scenes-and-reference-scope.md`.
Earlier records below describe their respective snapshots, not current motion.

Implemented the approved six-chapter layout against website snapshot
`d8ac861a7545d6f533c48e53c70d3cff20670711`. The layout plan was subsequently
recorded on main as `f40460135279e964481679cb7a1daf30882fb7e3`.

## Structure and ownership

`index.html` has the viewport Signal opening, waterfront Community, Creator
blueprint, one five-topic feature stage, honest Development/access status and
five native FAQ disclosures. It loads only `showcase.css`, `status-summary.js`
and `showcase.js`. Public scene data, geometry, HTML readouts, captions and
pressed controls are updated together. The original logo is used in header,
hero and footer; the original favicon is retained.

The archive keeps its content and CSS. Its only dependency change is loading
`status-summary.js` before `site.js`. The existing foundation-gate and observed
date validators were moved without weakening their checks; both entrypoints
now use the same summary function and saved evidence. `status.json` is unchanged.

## Visible state contracts

| Example | Stable visible difference |
| --- | --- |
| Community | Street delivery route / plaza gathering plus two budget priorities / aerial plot plus two weather examples. |
| Creator | Delivery chain or two independent starts and a separate goal; Inventory and Jobs add server blocks, HUD adds only a client block. Empty lanes remain explicit. All 16 mode/module combinations are covered. |
| Nearby objects | Shared 280×180 image/annotation canvas, radius 43 or 80, player at (140,90) or (55,55), eight fixed numbered objects. |
| Movement | Forecast path and open endpoint / crossed rejected estimate and return arrow / three shrinking offsets / confirmed snapshots with a separate intermediate display marker / held point and empty next slot. |
| Server regions | Exactly one owner in every state; preparation outline, interrupted border barrier and completed ownership transfer are distinct. |
| World groups | Left A context with A1/A2/A3 / right B context with B1/B2 / empty prepare-close lifecycle without active membership. |
| Plugin packages | Description and metadata document / Start–Tick–Stop sequence / closed public runtime entrance. |
| Perspectives | Three compact overview rows or one manually selectable large Player, Server or World perspective. |

Streaming's expected included identities are Downtown nearby **7,8**, Downtown
wide **4,5,6,7,8**, West nearby **1,4**, West wide **1,4,7**. The filled markers,
readout and accessible caption share those computed geometric selections.
The phone readout has a full count/label row and separate Included/Outside
columns, including at the observed 305 px content width.

Native feature links retain fragment history. Direct feature hashes and
historical role aliases reveal the corresponding panel. Back/Forward selects
the correct feature without resetting its local example. State buttons retain
focus. SVG marker IDs are instance-specific, including the perspective view.
Static default diagrams and native state descriptions remain in HTML without
JavaScript; enhanced controls appear only after binding succeeds. The FAQPage
schema uses the exact five visible question/answer pairs.

## Motion and media

The hero's navigation and scene use an intrinsic viewport grid. Ordinary sizes
occupy one viewport; enlarged text can grow the layout instead of clipping it.
The street camera moves at most 10 px / 1.035 on desktop, 4 px / 1.015 on small
screens. Harbor scroll seeking uses actual MP4 frames with a 0.58-shell-height
progress range, RAF coalescing, metadata readiness and seek-in-flight handling.
It does not autoplay or translate a boat cutout.

Chapter films play finitely, with at most one chapter video playing at once.
Offscreen, hidden-tab, pause, reduced-motion and Save Data gates stop media
work. Initial paint requests no MP4. Errors retain the matching poster. State
changes commit immediately and optionally use one finite 180 ms transition;
rapid selections finish the older transition. All choices remain functional
and geometrically distinct with motion disabled.

## Validation

- `node --check website/showcase.js`, `website/status-summary.js`,
  `website/site.js`, `website/make-preview.mjs`, `website/showcase-check.mjs`.
- `node --test website/check.mjs`: **192 passed, 0 failed**. The 184 existing
  archive/regression tests remain; eight new tests exercise visible geometry,
  all creator combinations, instance IDs, actual control handlers, native hash
  routing, reduced-motion final states, media gates, FAQ and offline alternates.
- `python -m unittest discover -s ops/flaremp-web -p test_deploy.py -v`:
  **4 passed**. Real temporary Git/HTTP tests include atomic failure recovery,
  rollback to a legacy release without new entrypoints, and syntax refusal for
  both new public JavaScript dependencies.
- Both private offline variants were generated successfully. Public alternate
  scenes embed their SVG image assets as data URLs; no MP4 is embedded or
  requested. Neither private HTML output is a tracked/public artifact.
- All baseline media, original logo/favicon, metadata support files and saved
  status match their source Git blobs byte-for-byte. No new artwork was made.
- Coordinated browser review observed distinct feature states on desktop and
  mobile, creator mode/module changes, paused interaction and native Back
  restoration. At 305 px content width the streaming readout has no collisions;
  the desktop review found no duplicate IDs or horizontal overflow. Final hero
  shells measured exactly 844 px at 390×844, 568 px at 320×568, 390 px at
  844×390 and 936 px at 1348×936, with logo, claim, copy, CTA, photo and
  film window visible. Production HTTP checks belong to the release review.

Public scripts plus CSS are about **20.4 kB gzip** combined (separate gzip
streams, default Python gzip settings), below the 50 kB target. The three
initially visible image files total **630,542 bytes**. These are asset/bundle
sizes, not measured network waterfalls or Core Web Vitals. Three-run cold LCP,
CLS and interaction latency lab measurements remain unmeasured; no fabricated
performance result is claimed.

## Release integration

The existing deployer requires the new public entrypoints and original urban
assets, syntax-checks all entry scripts and checks the public files over HTTP.
Health checks inspect the served index before requiring new entrypoints, so
retained releases predating the split can still be rolled back safely. Core
code, service/domain settings, automation and release-readiness data are not
changed by this implementation.
