# Actual object motion integration · 2026-12-01

Astra's accepted `object-motion/region-car.js` drives mesh, sync and streaming
in the fixed `urban-street-v2.webp` plate. District controls are removed; near
and wide share the same trajectory and differ in object visibility. Astra's
`plaza-people.js` drives world a/b/planned with three endpoint stills and the
approved fixed-camera walk. SDK remains an honest static planned concept.
No old feature camera module is loaded. Hero and upper layout are unchanged.

Each visible feature gets one stable controller. Shared car plates decode once;
mount and replay are fenced against stale pending selections. Native hashes,
Back/Forward, repeated selection and entry of an offscreen-selected topic
retain their choices. Quiet modes settle the selected final state. The person's
first poster decode resolves readiness even after an offscreen/quiet generation
change; stale image attachment remains fenced. A failed asset keeps the original
HTML image. The person's clip loads only on a visible requested walk; quiet and
Save Data use the small selected endpoint still.

Validation: **193 web tests**, preserving 184 archive regressions, plus **six
deployment tests**. Tests execute the actual Astra modules, including car
trajectories/correction/hold, near/wide visibility, replay cancellation,
controller readiness and latest-choice fencing, people clip replay/end/error,
quiet poster-only behavior, native fragments and inline offline resources.
Syntax checks cover all entry scripts. The parallel public-copy commit
`98b74b080e50da85bc1c88f7861d8d4dd4c37def` is semantically preserved, including
its footer, public summary tests and exact README historical append.

The complete portable script also executed with a native Skia Canvas backend
and embedded source/repair images: ready=true, zero changed pixels in the
upper 300 background rows, 88,338 changed pixels across car endpoints and
31,836 across near/wide endpoint images (RGB difference threshold 30). These
are visual-composition checks, not product performance. The private HTML
bundles include the people's clip and endpoint stills as data URLs. Existing
licensed films retain their poster-only portable treatment.

The deployer checks nested required paths, syntax and conditional HTTP health
for both controllers/assets, while retained legacy/camera-only releases remain
rollback-compatible. Prototype HTML, `_qa-plaza` and working atlases are excluded
from the release commit. Source image/film/logo bytes, saved core status and
release gates remain unchanged. Operator copy is sourced separately in
`server-operator-facts.md`; public code visibility conveys no license or public
client/server availability.

Final browser review confirmed an actual vehicle move from normalized position
0.023 to 1.000 at the identical 911.234 × 512.828 canvas rectangle. Paused blocked
handover settled at 0.360 with A retained; near/wide had the same final physical
position but different object visibility. The integrated people clip reported
playing at 0.033 and finished beside the truck with the camera fixed. At 390 px
and 320 px frame widths, usable document widths were 375 px and 305 px without
horizontal overflow. The narrow operator list, Public development summary and
public GitHub source link were reviewed. No SVG feature diagrams were present.
