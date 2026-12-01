# FLAREMP web deployment

The operator authorized publishing the web application at https://flaremp.net
on 2026-12-01. This supersedes older prototype-only/no-public-deployment notes
for this web application. Client/server core releases remain a separate workflow.

The krelIT server polls `Xivonaut/flaremp:main` approximately every 60–70 seconds
with a dedicated, read-only GitHub deploy key. Only a change to the `website/`
tree triggers a release. The service runs as `flaremp-deploy`, with restricted
filesystem access and CPU/memory limits. No root-owned repository code runs.

Before activation it checks required files, JSON, JavaScript syntax and the full
`node --test check.mjs` suite. Only public web extensions are copied; README and
test/build scripts are excluded. Caddy serves `/srv/flaremp/current`, an atomic
symlink to a checked release. HTTP checks on a loopback-only listener verify
the served commit, main page and assets. A failed check restores the old link.
Five releases are retained, including the active and preceding release.

## Server configuration

- Deployment program: `/usr/local/lib/flaremp-web/deploy.py` (root-owned).
- Configuration: `/etc/flaremp/deploy.json` (root-owned, no secrets).
- Service/timer: `flaremp-web-deploy.service` / `flaremp-web-deploy.timer`.
- Private checkout, lock and key: `/var/lib/flaremp-deploy/`.
- Caddy import: `/etc/caddy/flaremp.Caddyfile`.
- Public release metadata: `https://flaremp.net/release.json`.

The `deploy.json` fields are `remote`, `branch`, `root`, `state`, `node`,
`ssh_command`, and `health_url`. The last is `http://127.0.0.1:19876`;
the SSH command pins GitHub host keys from its TLS-authenticated `/meta` API,
uses only this deploy key, and requires strict host verification.

## Operations

```sh
systemctl status flaremp-web-deploy.timer
journalctl -u flaremp-web-deploy.service -n 40 --no-pager
systemctl start flaremp-web-deploy.service
```

Rollback to the preceding release also pauses deployment, preventing an
automatic redeploy of the rejected version. Run as the deployment user:

```sh
runuser -u flaremp-deploy -- python3 /usr/local/lib/flaremp-web/deploy.py --rollback
```

Resume after fixing `main`:

```sh
runuser -u flaremp-deploy -- python3 /usr/local/lib/flaremp-web/deploy.py --resume
```

Stop/start the timer to disable/enable automatic checks. Caddy and existing
Schrott und Wunder services do not restart during application updates.
The production test runtime is an isolated Node v24.23.0 executable at
`/usr/local/lib/flaremp-web/node`, downloaded from nodejs.org and verified
against the release's SHA256 manifest. Distro Node 18 is insufficiently fast
for this suite on the CPU-limited worker. Update the isolated runtime deliberately.

An initial setup requires installing the test runtime, setting up the system
user, root-owned program/configuration, dedicated key and these service units.
Validate the complete Caddy configuration before reloading it.
