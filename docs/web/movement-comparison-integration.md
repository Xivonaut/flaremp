# Approved comparative Movement integration · 2026-12-01

Integrated on main baseline `ae1a0cf0d5ca4f05e0474f0558a58e300253f9ff` after
Root approved Astra's isolated browser proof. The frozen comparison module
replaces `object-motion/region-car.js`; only sync mounts it with
`comparison:true`. Region and streaming remain single-view. No new images,
assets, camera moves, people motion or core behavior were introduced.

Client display and Server accepted share the exact fixed 900×300 source crop.
Independent positions expose prediction before confirmation, rejected estimate
reset, a gradually removed display offset, movement between discrete snapshots,
and a client held at its last update while the server continues. External labels
explain each phase. Start, Key moment and Result are native inspectable buttons.
**Normal playback holds Result. Quiet/paused `settle()` intentionally holds Key
moment, not Result**, preserving the visible causal distinction. Choice and
checkpoint buttons remain functional under reduced motion and Save Data.

`movement-compare.css` is loaded after showcase.css. Its scoped class removes
the parent aspect-ratio lock and hides only the fallback image inside the active
comparison. Panes stack below a 660 px feature-container width, with a matching
viewport fallback. The hero, source link, seven operator facts and World stills
are untouched.

Validation: **194/194 web tests**, **7/7 deploy tests**, changed-script syntax
checks and both standalone preview variants passed. Tests execute the actual
module and inspect independent positions, phases, all manual checkpoints,
quiet diagnostic states, native routing and inline embedded source/repair data.
The deployment fixture rejects missing comparison CSS and successfully rolls
back to a preceding object release without that stylesheet.

Native Skia execution of the actual complete inline bundle also confirmed five
paired raster comparisons. At Key moment, client/server positions and changed
pixels above RGB-difference 30 were: prediction .780/.020 and 87,830; correction
.940/.310 and 71,871; smoothing .755/.555 and 42,551; interpolation .284/.570 and
56,832; hold .160/.830 and 79,792. All first 20 image rows were pixel-identical
between client/server: the background/camera did not move. Result agreed for
prediction, correction and smoothing, while interpolation and hold retained
their intended lag. These are artwork checks, not measured network behavior.

Proof HTML and `region-car.compare.js` are working review files and are excluded
from publication. The productive JS/CSS are exactly the approved Astra sources.
