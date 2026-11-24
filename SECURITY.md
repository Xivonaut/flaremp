# Security boundary and threat model

The server is the authority. Clients are untrusted input sources. Never trust client-provided identity, entity creation, money, inventory, ownership or dimension. Validate message length, version, permissions, numeric values, freshness and rate. Reject invalid commands before world mutation. Bound all network queues, session counts, entity counts and replay history. Fail closed on invalid authorization or missing protocol compatibility.

The local host has no external network listener, authorization tokens, database or third-party code execution; identities are synthetic fixtures. Admission is a trusted in-process operation, and each returned endpoint is bound to one session with bounded command and snapshot queues. This is a development simulation, not a public server. An externally reachable deployment requires a vetted authenticated encrypted transport, per-session authorization, rate limits, robust shutdown and limits tested under load. Do not implement custom cryptography.

Resources must use isolated runtimes with explicit capabilities, limits and audit logs. Do not execute arbitrary code in the tick loop. Sensitive persistent transactions require atomicity and idempotency.

The original fixture codec accepts only complete, bounded v1 frames. Unknown versions, wrong directions, malformed lengths and invalid values are rejected before enqueueing. The input frame carries no session or entity identity; the local endpoint supplies the session binding. Codec validation supplements server-side authorization and simulation validation; it is not authentication or an encrypted transport.

Client prediction and interpolation are presentation-only. The shared pure movement helper does not confer authority. The client still submits validated sequenced axes, never authoritative entity positions. Prediction history and remote interpolation samples are bounded and discontinuities clear pending presentation state.

Synthetic dynamic entities are initially server-owned. Only trusted single-writer host code may grant, renew, revoke or despawn them. A typed local movement command cannot set ownership or position; the bound session, current lease generation, strictly increasing input sequence, validity window, same dimension, proximity and finite axes must all satisfy server validation. Handover and revocation discard pending input; disconnect and expiry fail closed. This is not an external authorization interface, and the v1 fixture codec does not expose ownership commands.

No Rockstar proprietary binaries, leaked assets, reverse-engineered private protocols, intrusion, or security bypass code is permitted in this repository. Use only original fixtures and authorized public interfaces. Report security issues privately to the repository owner; avoid committing secrets, tokens or player personal data.
