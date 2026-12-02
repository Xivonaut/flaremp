# Separate reference-server website

## Language-route update · 2026-12-02

The reference vhost also serves the reviewed German page at
`/reference-server.de.html`. The main-host redirect snippet sends that path
to `https://reallife.flaremp.net/reference-server.de.html`, just as the
English path redirects to the reference root. The main teaser keeps both
links relative; the standalone offline preview rewrites them to their public
destinations. No account or platform-only path is served on the reference
vhost.

The reviewed release includes separate `reference-robots.txt` and
`reference-sitemap.xml` files listing only the English root and German
reference page. The reference vhost will expose them as `/robots.txt` and
`/sitemap.xml` after its matching Caddy configuration is installed and
validated. Until then those two public paths return 404. The platform sitemap
remains scoped to `flaremp.net`.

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
once before the existing `flaremp.Caddyfile` import, so the redirect snippet is
defined before its use. Validate before reload. It serves only the
reference page, its own CSS/JS and the listed original shared images. Other
paths return 404, including the platform's development archive and status data.
The root is the same atomically switched, tested release directory as the
platform, so both pages receive checked updates together. The hosts remain
separate in routing, content and canonical URL.

The main teaser links to `./reference-server.html`, which remains a working
separate-page fallback while DNS setup is pending. After the page release,
public DNS and HTTPS have been verified, import `flaremp_reference_redirect`
inside the existing `flaremp.net` block. This redirects `/reference-server.html`
to `https://reallife.flaremp.net/`. The private loopback
listener at `http://127.0.0.1:19877/` exercises the reference host's routing
without waiting for public DNS or a certificate. Public HTTPS is verified only
after DNS has propagated and Caddy has obtained its certificate.

Automatic website deployment never changes DNS, Caddy configuration, game
services or core branches. It does not create a publicly playable server.

## Verified rollout · 2026-12-01

NOEZ accepted the new `reallife` A record to `5.231.3.251` with a five-minute TTL.
The original four apex/www/TXT/MX records remained present. Public DNS resolved
to the configured IPv4 address. Caddy obtained a publicly trusted certificate;
an ordinary certificate-validating HTTPS request returned the reference page
with status 200. No additional domain or hosting product was ordered.

The main website release is `b3ca4f3b1169e2093dbbe5e1fc3609d8b91e079c`.
The dedicated vhost uses the same atomic release. Platform-only paths return
404 there. The main-host redirect is installed after public HTTPS verification;
the relative reference link therefore opens the separate subdomain.
