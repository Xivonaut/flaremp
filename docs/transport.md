# Transport design and acceptance gates

Scope: original synthetic FLAREMP fixtures only; no game protocol, released binaries, private interfaces, external target or deployment. This is a plan for an authenticated transport, not a claim of an implemented listener.

## Present foundation

The original v1 codec remains independent from transport. The local ordered-record assembler and compatibility offer/accept protocol are implemented and tested. The trusted local framed adapter feeds the existing session-bound bounded queues. It never establishes identity from a peer offer or owns an external socket. See [protocol](protocol.md).

### Independent finite native processes (ADR-125)

The explicit `--pipe-fixture TICKS` mode of `flare-server` and `flare-client-fixture` runs one original lockstep conversation over binary stdin/stdout. The supervisor `sdk/fixture/pipe-transport.ts` starts two operator-selected local executables without a shell, connects opposing pipes with stream backpressure and verifies exact independently counted bytes against both child reports. No transcript buffering, discovery, listener or external address. The server owns admission and identities; the client uses its own prediction, confirmed view and reconciliation. A static visible object and a hidden other-dimension object check visibility. After negotiation, each tick receives one fixed sequenced input; after tick one it also receives the previous accepted ACK or a resync every 17th tick. Blocking pipe I/O occurs only outside `tick_once` in this finite test mode.

Each reader validates the existing four-byte length prefix against the expected record-kind cap before allocating or reading the payload. Strict phase, EOF and exact counters guard fixture correctness; the 1–3,600-tick cap, exact per-direction byte ceiling, 1 KiB diagnostic ceiling per child, 15 s supervisor deadline and 1 s termination grace bound the session. A shorter trusted deadline can test cleanup. This does not change the v1 wire layout, establish authenticated identity, implement an independent paced network host, or claim external transport semantics. Native Windows validation remains a CI gate.

### Trusted framed resume and controlled process replacement (ADR-126)

The explicit two-segment profile starts one server and two sequential native client processes; after the first exits successfully and its exact phase report/bytes match, the supervisor replaces its end of the pipes. The server retains one world and session, advances three unpaced suspended ticks within a six-tick grace, and renegotiates before trusted resume under a new connection ID. The old framed endpoint and decoder are discarded. The replacement has no old presentation or snapshot history and reconstructs a full view before the following acknowledged delta; the original input sequence continues while the world tick advances by the suspension interval. The total remains at most 3,600 active ticks plus three suspended ticks, one overall watchdog, two per-client exact byte budgets and aggregate server budget. Missing/incompatible offers or process failures terminate the fixture; there is no retry loop. The first client exits deliberately at a checked boundary, not a crash. No authentication credential, uncontrolled reconnect, socket or real-time recovery guarantee is implied.

### Explicit supervised hard stop (ADR-127)

The two-segment supervisor optionally starts its first client in a dedicated crash-barrier mode. After validating the final snapshot, with its application ACK unsent, the native client emits an exact diagnostic line and waits for supervisor termination inside the active presentation call. EOF or another byte releases the wait only as failure; truncated final views never emit the barrier. The supervisor independently checks counts/bytes, stops that explicitly owned child with `SIGKILL`, checks the matching process-close signal, then runs the unchanged controlled replacement. One forced stop, one retained server and one replacement, all within the original tick/byte/deadline caps. This tests a real hard stop at an intentionally chosen boundary, not arbitrary crash recovery, autonomous retry, persisted clients or a network reconnection. No client-provided identity or executable path is accepted.

### In-flight input cut (ADR-128)

The optional `--input-cut` profile sends the first client's last input but prevents its resulting snapshot from reaching that client. The first process reports the exact previously accepted view prefix; if presentation is initialized it must have one pending prediction and its previous acknowledged sequence. The supervisor's bounded transform forwards only the independently calculated prefix and discards precisely the one final 66-byte delta or 91-byte full record span. It waits for both the exact barrier report and the entire expected server-produced byte count before stopping the owned client; no transcript retained. The replacement uses the same trusted resume path, full-view reset and continued sequence. Its position oracle includes the committed pre-cut input exactly once. The output explicitly distinguishes server-produced frames/bytes from client-applied views and the withheld bytes. Original fixed local stream only; not a network loss simulator or generic packet proxy.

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

Rechecked on 2026-11-30 with the normal offline Cargo package workflow; both crates remain unavailable. Continue transport-independent protocol/ownership generation and bounded local integration evidence, without adding unauthenticated networking or substituting custom cryptography. The encrypted transport dependency gate remains open.

ADR-142 adds a capability-scoped generation-fenced input frame to the original local framed adapter only. The finite native player-only pipe contract declines optional ownership or rejects required ownership at initial and resumed negotiation; existing record and snapshot byte contracts are preserved. Lease delivery, independently authenticated identity and actual encrypted network integration remain pending.

Before proceeding, make approved dependencies available through the normal package workflow, select and review locked versions/licenses/advisories, compile/test exact commit on Linux x86_64 and Windows x86_64, and prove encrypted independent localhost clients with certificate and application authorization checks. Verify controlled loss/jitter, rate limits, boundedness, resumed identities and metrics before any later external listener is considered. Actual wire bandwidth, latency and loss remain unmeasured. Existing local simulations stay runnable while this dependency gate is open.
