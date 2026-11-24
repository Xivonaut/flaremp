# Transport design and acceptance gates

Scope: original synthetic FLAREMP fixtures only; no game protocol, released binaries, private interfaces, external target or deployment. This is a plan for an authenticated transport, not a claim of an implemented listener.

## Present foundation

The original v1 codec remains independent from transport. The local ordered-record assembler and compatibility offer/accept protocol are implemented and tested. The trusted local framed adapter feeds the existing session-bound bounded queues. It never establishes identity from a peer offer or owns an external socket. See [protocol](protocol.md).

## Candidate production transport (planned, not selected for release)

Evaluate a maintained, licensed Rust QUIC implementation with a vetted TLS backend (candidate Quinn + rustls) against original localhost headless fixtures. The standards basis is [RFC 9000](https://www.rfc-editor.org/rfc/rfc9000), [RFC 9001](https://www.rfc-editor.org/rfc/rfc9001) and optional [RFC 9221](https://www.rfc-editor.org/rfc/rfc9221). QUIC gives independent reliable streams; its optional datagrams have negotiated size constraints and are not reliable stream records. Do not assume a 1,024-byte application delta always fits a path or datagram.

Design gates:

- Use vetted libraries and normal certificate verification; never custom cryptography or permissive peer verification. Disable early application mutation until authenticated admission. Separate TLS identity/transport security from application account authentication and authorization.
- Reliable ordered control: compatibility negotiation, authenticated admission/resume, lifecycle and application ACK/resync; fixed bounded record parser and explicit timeout/rate/buffer limits. An accepted compatibility offer is not proof of identity.
- Transient delta/input delivery: use a supported datagram channel only after negotiation and the library's actual size/availability checks. Otherwise explicitly defined reliable delivery with bounded/coalesced queues. Full keyframes and oversized snapshots use bounded reliable record delivery; no homemade fragmentation or external traffic injection.
- World writer remains single-authoritative. Transport I/O, encryption and encoding stay outside ticks; session-bound typed commands enter bounded mailboxes. ACK semantics still reference only client-applied confirmed snapshots, not transport-level delivery. Discard outdated traffic on endpoint replacement.
- Bound pending handshakes, connections, per-direction bytes, concurrent streams, record buffers, connection deadlines and reconnect grace. Admission cannot proceed until credential and permission checks succeed. Test shutdown, slow consumer pressure, malformed records, expiry and duplicate login in owned localhost fixtures.

## Dependency and verification status (2026-11-24)

The workspace currently has no third-party dependency. `cargo info quinn --offline` and `cargo info rustls --offline` both report the crate absent from the available registry cache. The authorized environment has restricted network access. No dependency version is pinned or claimed vetted yet; no listener, credentials, authentication or TLS implementation is added as a workaround.

Before proceeding, make approved dependencies available through the normal package workflow, select and review locked versions/licenses/advisories, compile/test exact commit on Linux x86_64 and Windows x86_64, and prove encrypted independent localhost clients with certificate and application authorization checks. Verify controlled loss/jitter, rate limits, boundedness, resumed identities and metrics before any later external listener is considered. Actual wire bandwidth, latency and loss remain unmeasured. Existing local simulations stay runnable while this dependency gate is open.
