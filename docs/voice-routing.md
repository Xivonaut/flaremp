# Local voice recipient model (original synthetic fixture)

`sdk/fixture/voice-routing.ts` is a data-only in-process precursor, not a voice service. `LocalVoiceRouter(radius=30,maxRecipients=32)` accepts complete strictly increasing trusted snapshots of at most 128 synthetic participants through `replace`. The caller is the trusted server-side owner; copies and validation precede replacement. The snapshot contains exact nonzero uint64 identity and generation, bounded world coordinates, dimension, speak/listen grants, optional radio channel (1–4096) and optional phone peer identity/generation.

`route(boundSender, mode)` returns frozen recipient identities, not audio. It never accepts an override for recipient, position or membership. Unknown/stale or muted senders yield none. Listening permission is required in all modes. Proximity requires same dimension and inclusive radius, nearest first then ascending ID. Radio uses matching trusted membership across dimensions and sorts by ID. Phone requires both participants to reference each other's exact current identity/generation. Self is excluded; at most 32 recipients are returned. Changing a snapshot removes old membership; generation authority remains with the trusted caller. A real transport must authenticate the sender, verify the current recipient generation at delivery, enforce rate limits, integrate consent/moderation and establish encrypted media and signaling. No recording, audio, microphone permission, real voice networking or game integration is present.

`plan(boundSender, mode)` returns a frozen caller-owned, one-use recipient plan with a count and `consume()`. Consume once immediately or after at most one numeric snapshot revision increment; it rechecks sender generation, speech permission and mode-specific scope (dimension/channel/phone peer) then intersects the original identity list with current bounded selection, including listening permission. No additional recipient may be added and the router stores no plan queue. This is a local authorization model, not actual packet delivery, and does not replace authenticated transport checks.

Optional third/fourth constructor arguments cap admitted plans per sender (1–8) and revision (1–1,024). All modes share the budget; a valid request consumes one unit even if no recipient qualifies. Unknown/stale/muted senders cannot allocate budget entries. A valid complete new snapshot resets the counters; invalid snapshots do not. Denied plans return an empty one-use result. `planBudgetStats()` exposes only aggregate per-revision counts and the number of tracked senders (max 128). Pure `route` remains a trusted diagnostic operation, not a media admission path. These are local work-count bounds, not time-based or network byte limits; actual transport admission still needs independent enforcement.

`planFrame(boundSender, mode, encodedBytes)` wraps one admitted recipient plan and accounts a trusted encoded-size observation of 1–1,200 bytes. `consume()` revalidates recipients, charges their count times size against the current revision's fixed fanout budget (optional fifth constructor argument, 1–262,144 bytes), and returns an empty result if the whole fanout exceeds remaining budget. Repeated consume never charges again. `frameBudgetStats()` exposes accounted bytes and admitted/denied frame counts. New accepted snapshots reset accounting; stale/invalid ones do not. The budget models only local synthetic encoded payload copies, not packet headers, retransmissions, actual traffic or fairness; the future transport must derive size from actual encoding, not trust client-supplied metadata.

Local verification (Node 24):

```sh
node --test sdk/fixture/voice-routing.test.ts
node examples/voice-fixture/profile.ts
```

The profile routes only synthetic identity pairs, not packets or audio. See `docs/performance.md` for observed local computation; production voice, radio and phone acceptance remain open.
