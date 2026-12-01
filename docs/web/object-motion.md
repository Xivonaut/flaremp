# Fixed-camera vehicle animation

The street scene animates the gray coupé from the accepted original artwork. The camera, foreground pedestrian, distant vehicles, buildings and waterfront stay fixed. The car follows one short perspective path across the intersection. Its wheels rotate using the original photographed spokes. The cast shadow travels with it, with three smaller contact shadows at the individual tyre footprints. This is a local presentation of feature concepts. It does not connect to a game, server or tracking service.

## Source and derivative

| Material | Origin | SHA-256 |
| --- | --- | --- |
| `website/urban-street-v2.webp` | Existing approved 1672 × 941 street concept. The original prompt and production record are in `docs/brand/urban-asset-prompts.md` and `website/ASSETS.md`. This image supplies all vehicle pixels and the surrounding scene. | `6dbd4d9eb38967f534aedac3adee6a8d27971a82e5e9f103107ed6ddcdb305d5` |
| Clean street plate | An edit of that same source using built-in ImageGen, directed by Astra. The master has the same 1672 × 941 pixel size. Only a small region of this edit is required for delivery. | `5d5ba8a02111b882fb28af964dc637d2676ac85f12fc6c6e16af72a1e5748db4` |
| `website/object-motion/coupe-clean-patch.webp` | Registered 892 × 244 crop of the clean plate, starting at original coordinates (460, 325). WebP quality 93, metadata stripped. A feathered mask limits the repair to the asphalt, quay and traffic formerly occluded by the car or its shadow. | `b765f3b251cc94d5d04530d9c487ffa02700dfe3d3feaf425c2cbbdc86bc653b` |

The clean plate was generated with this instruction and the approved source as its sole reference.

> Production VFX invisible clean background plate for the attached existing cinematic city still. Match original frame dimensions/aspect, lens, exact locked-off camera and align every existing pixel of streetscape. Make ONE local correction only: remove the prominent gray two-door sports coupe in the center-right of the intersection, including its little sharkfin aerial, both wheels, and its horizontal road shadow. Reconstruct the now-exposed asphalt, unobtrusive empty strip of quay, distant river railing, pavement and underpass correctly with coherent existing perspective, golden evening light and asphalt grain. The area formerly occupied by the car is EMPTY road. Absolutely preserve everything else: pedestrian next to camera and on right, pickup in distance, poles, cranes, signal lights, skyline. No new car, shadow, writing, props or embellishments. This is a precisely registered clean plate, not a new composition or wider crop. The shot will be composited behind original pixels and the original moving car.

The generated full plate is a working master. The runtime depends only on the original WebP and the cropped patch. It extracts the body and rims from the original in memory and reconstructs the long cast shadow from the registered brightness difference. The motion is a composited 2.5D illustration. It does not model steering, calculate collisions or generate new camera viewpoints.

## Controls

| Concept | Keys accepted by the controller | Visible change |
| --- | --- | --- |
| Region handover | `a`, `prepare`, `blocked`, `b` | Arrive in A; approach the crossing; brake, wait and back up; continue across into B. |
| Movement | `predict`, `reconcile`, `smooth`, `interpolate`, `hold` | Anticipate forward motion; return the represented vehicle to a corrected location within 35 ms; ease out a small position error; follow a continuous intermediate trajectory; brake and hold the final position. |
| Nearby objects | `near`, `wide` | The physical path and camera are identical. In the shorter range the full car and footprint fade out after the example boundary. In the wider range they remain visible at the same distant endpoint. |

Serve `website/object-motion/region-car.js` with the original street photo and patch. Call `FlareObjectMotion.mount(frame, {initial, source, patch})`; the two URL overrides are optional and also accept embedded URLs for a portable preview. Keep the existing image as a fallback. Once `controller.ready` resolves true, `play(key, true)` runs a finite take, including when a visitor reselects the same option. `play(key, false)` or `settle()` presents the endpoint. `seek(key, normalizedTime)` renders a deterministic frame for comparison. `destroy()` releases observers and listeners. Reusing the same frame returns the existing controller. Concurrent mounts of the same source pair reuse their prepared plates. The integrator owns focus, captions and the selected feature. Controls and captions work independently of canvas availability.

The longest animation runs for 3.95 seconds. Offscreen stages, hidden pages, manual pause, reduced motion and Save Data show the appropriate endpoint. The implementation uses one animation-frame handle per playing instance.

## Verification

The JS painter produced an 86-frame region crossing and 95-frame interrupted take, each at 24 fps and 1200 × 676 for review. In source-resolution canvas output, 105,896 pixels differ by more than one RGB level between the start and end of the completed crossing. No pixel beyond the vehicle and its moving ground-shadow region changes above that threshold. The interrupted take holds at the crossing before the displacement reverses. Browser review on the interactive stage separately confirmed a fixed 1132 × 637 canvas, actual forward movement of the car and a settled endpoint.

All eleven takes were rendered through the same painter for verification. The final held image was pixel-identical at 80% and 100% of the hold take. The range examples had identical initial pixels and the same final physical pose. At the endpoint the near image equaled the clean street plate while the wide image still contained the car. Correction, smoothing and interpolation were checked against distinct time histories. These measurements describe the showcase artwork and local presentation only.


## Approved Movement comparison mode

`mount(frame, {comparison:true, initial:'predict', source, patch})` enables the
approved two-view presentation for Movement only. The same source crop and
clock are used for independent `Client display` and `Server accepted` positions.
Phase labels are outside the photographs. Three native checkpoints expose
Start, Key moment and Result, including with reduced motion. Normal finite
playback holds Result; `settle()` and `play(key,false)` deliberately show Key
moment so the causal difference remains visible while paused. Load
`object-motion/movement-compare.css` after the public base stylesheet. Region
and relevance mounts omit comparison mode and keep their original behavior.
