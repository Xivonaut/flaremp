# FLAREMP Web Experience (private prototype)

Static HTML, CSS and JavaScript; no dependencies or game content. The two world-layer buttons are a browser-local illustrative demo, not a game or server connection. The SDK and mesh illustrations are explicitly planned, not available APIs. Downloads and registry are deliberately not active.

## Local review

From `website/`:

```sh
node --test check.mjs
python3 -m http.server 8080 --bind 127.0.0.1
```

Open `http://127.0.0.1:8080/` locally. The snapshot requires HTTP; no deployment is configured or authorized. Browser visual QA is separate from the automated synthetic DOM tests.

## Refreshing status

Read `ROADMAP.md` at the exact head of the core draft PR, and query the workflow runs for the same head. Update `status.json` with a timestamp, exact commit, roadmap blob, current CI conclusion (or no run), source and milestone details. `code` means implementation present, not production ready; `verified` requires the roadmap acceptance gate and recorded exact-commit evidence. Never infer a successful workflow from an empty status list, nor advertise a download absent a verified release. The UI links to the core revision and workflow for authorized repository readers.

## Review record, 2026-11-24

- Core revision `87668e5038fa08607cc16d7bc4b9b8ee0be4b214`; roadmap blob `e2f7fe2ce2155a799c23b74fd9587e0f22db1928`.
- Exact-revision workflow `45345540803`: completed, failure. 53 Linux tests reported by the core roadmap; no production client or external server.
- Website validation with Node v24.22.3: `node --test check.mjs` passed 4/4 tests (schema, navigation targets, status/evidence render, dimension and motion controls, missing-snapshot fallback). Synthetic DOM only; real-browser rendering and mobile visuals remain unverified.
