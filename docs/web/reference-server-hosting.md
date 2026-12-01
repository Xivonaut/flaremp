# Separate reference-server website

FLAREMP is the multiplayer platform. Its planned Reallife reference server is
a separate consumer of that platform. Work, economy, homes, government and
weather belong to the reference-server vision, not mandatory platform rules.

The main site contains only a compact reference link. The independent page is
`website/reference-server.html`, canonical `https://reallife.flaremp.net/`, with
its own stylesheet and script. The page explicitly describes a planned server;
this hostname provides a website, not a game listener or available game access.

## DNS and serving

Create an A record `reallife` in the existing NOEZ zone `flaremp.net`, targeting
`5.231.3.251`. Do not replace apex/www records, mail records or nameservers. No
AAAA record is required for this IPv4 host. Creating this record does not order
a domain or hosting product.

Install `ops/flaremp-web/reference.Caddyfile` under `/etc/caddy/` and import it
once from the existing Caddyfile. Validate before reload. It serves only the
reference page, its own CSS/JS and the listed original shared images. Other
paths return 404, including the platform's development archive and status data.
The root is the same atomically switched, tested release directory as the
platform, so both pages receive checked updates together. The hosts remain
separate in routing, content and canonical URL.

The main teaser links to `./reference-server.html`, which remains a working
separate-page fallback while DNS setup is pending. After the page release,
public DNS and HTTPS have been verified, add a main-host redirect for
`/reference-server.html` to `https://reallife.flaremp.net/`. The private loopback
listener at `http://127.0.0.1:19877/` exercises the reference host's routing
without waiting for public DNS or a certificate. Public HTTPS is verified only
after DNS has propagated and Caddy has obtained its certificate.

Automatic website deployment never changes DNS, Caddy configuration, game
services or core branches. It does not create a publicly playable server.
