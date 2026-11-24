# FLAREMP Web Experience (private prototype)

Static HTML, CSS and JavaScript; no dependencies or game content. The world-layer and interest-radius buttons are browser-local illustrative demos, not a game or server connection. The SDK and mesh illustrations are explicitly planned, not available APIs. Downloads and registry are deliberately not active.

## Local review

From `website/`:

```sh
node --test check.mjs
python3 -m http.server 8080 --bind 127.0.0.1
```

Open `http://127.0.0.1:8080/` locally. The snapshot requires HTTP; no deployment is configured or authorized. Browser visual QA is separate from the automated synthetic DOM tests.

## Refreshing status

Read `ROADMAP.md` at the exact head of the core draft PR, and query the workflow runs for the same head. Update `status.json` with a timestamp, exact commit, roadmap blob, current CI conclusion (or no run), source and milestone details. `code` means implementation present, not production ready; `verified` requires the roadmap acceptance gate and recorded exact-commit evidence. Never infer a successful workflow from an empty status list, nor advertise a download absent a verified release. The UI links to the core revision and workflow for authorized repository readers. Optional `localBenchmark` data must be sourced from the same core commit and exact `docs/performance.md` blob; remove it if not confirmed. If the current report carries a historical measurement, set `measuredCommit` to the earlier verified measurement revision and describe the distinction in `scope`; do not call it a rerun. `localCheckpoint` must likewise point to the current source report and checkpoint documentation. Encoded volume is not wire throughput, and synthetic P99 is not paced server acceptance.

## Review record, 2026-11-24

- Core revision `87668e5038fa08607cc16d7bc4b9b8ee0be4b214`; roadmap blob `e2f7fe2ce2155a799c23b74fd9587e0f22db1928`.
- Exact-revision workflow `45345540803`: completed, failure. 53 Linux tests reported by the core roadmap; no production client or external server.
- Website validation with Node v24.22.3: `node --test check.mjs` passed 4/4 tests (schema, navigation targets, status/evidence render, dimension and motion controls, missing-snapshot fallback). Synthetic DOM only; real-browser rendering and mobile visuals remain unverified.

## Review record, 2026-11-24 09:30 CET

- Core revision `9559e938655c58687436b9a205f3e2760fcf880a`; roadmap blob `640c35c26819a5d6e17cb66150521470fb87040e`; performance report blob `df1539856592abf5320654956ff51b2129dcbd53`.
- Exact-revision workflow `45353366648`: completed, failure. 57 Linux tests reported by the core roadmap. M15 has code in separate draft; no milestone is formally verified.
- Local benchmark panel describes only the documented 600-tick dense synthetic run, including worst-tick limits; concept radius buttons are independent of the actual core or benchmark.
- Website validation: `node --test check.mjs` passed 6/6 tests covering schema, navigation, status and evidence, motion, both concept interactions, failure fallback and rejection of a benchmark attached to a different core revision. Visual browser QA remains pending.

## Review record, 2026-11-24 10:30 CET

- Core revision `bb28508a31113a3e551586480ee0e03b502c549e`; roadmap blob `33cfec78655fc774b9605bd9ebf32aee1ca3bc76`; performance report blob `5cfa86425d528b0b370eeb1fd5f484406ee7de1c`; checkpoint documentation blob `c786de3e22f4e3779394354a4859e42097538543`.
- Exact-revision workflow `45362098127`: completed, failure. 64 Linux tests reported by the core roadmap. The previous streaming measurements are explicitly identified as measurements of `9559e93`, not a rerun on the new revision. Current checkpoint evidence separates in-memory copy, encoding and restore timings; no disk latency or production guarantee.
- Original SVG coastline and persistence visualization; no game imagery or external assets. The private prototype has no public deployment configuration.
- Local checks: `node --test check.mjs` passed 8/8. Internal desktop browser preview loaded the exact snapshot and both benchmark panels; visually inspected hero and technology layouts, clicked pause, wider interest radius and dimension B, and confirmed updated pressed states and captions. Preview stopped after QA. Dedicated mobile viewport and full accessibility audit remain pending.
