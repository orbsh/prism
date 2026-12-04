# 0023 — The renderer is an ordinary booth

> **Languages:** [English](0023-the-renderer-is-an-ordinary-booth.md) (primary) · [中文](0023-the-renderer-is-an-ordinary-booth.zh-CN.md)

**Status:** Accepted (2026-12-04). Case recorded for aura ADR-0057; depends on aura ADR-0012 (routing) and prism ADR-0018 (devices and users).

## Context

Every frame the page draws arrives as an event. Somebody has to take those events off the realm and put them on the sockets, and the venue is the only process that knows which socket belongs to whom.

The venue could have been a special case in the engine — a hook, a transport adaptor, a callback the host wires up at boot. It is none of those: `renderer` is a booth registered like any other, with one `ReceiveDecl` and a Rust body. This record says what that case looks like in practice, and what it buys, since aura ADR-0057 argues from it.

## The declaration

```rust
receives: vec![aura_booth::ReceiveDecl {
    // WITH the star: aura recognises a wildcard by `event.ends_with('*')`, and a
    // declaration without it would bind an exact queue named `ui:` that nothing
    // publishes to — the route matches, delivery silently never happens.
    event: format!("{UI_PREFIX}*"),          // "ui:*"
    entry: None,
    resolution: aura_booth::RouteResolution::Singleton,
    wildcard: true,
    // The venue's fan-out is public: the gate it enforces is on the events it
    // delivers, never on the act of delivering them.
    auth: false,
}],
concurrency: aura_booth::Concurrency::Queued,
```

`Singleton` because the venue is one process, not one per client; a view event names its renderer in the payload when it cares (`device`), and the fan-out happens inside the handler. `Queued` because one handler sending to many sockets should not be re-entered by the next frame.

## What the body holds

The table of live connections, and nothing else:

```rust
type UiConns = Arc<Mutex<HashMap<u64, UiConn>>>;

struct UiConn {
    tx: mpsc::UnboundedSender<Vec<Content<Value>>>,  // one message = one action list
    device: identity::DeviceId,
    user: AuthField,                                // resolved server-side at every uplink
}
```

No socket is in that table. Each connection's writer task owns its half of the wire and reads from the receiving end of `tx`; the booth can only look connections up and enqueue. That is why a slow page cannot block the booth, and why the cost of the choice is unbounded queueing rather than backpressure: `let _ = c.tx.send(ops.clone())` drops into a channel whose reader is gone, and the entry's lifetime belongs to the connection task, never to the sender.

## What the handler does

1. **Reads the route off the envelope.** A Rust body is not told which concrete event fired, so the emitter states the recipient event in `name`, marked with the same `ui:` prefix; the venue strips the marker and forwards the payload — the page is not a party to this vocabulary.
2. **Resolves the reach.** `device` is one connection, `user` every live device of one account, neither is everyone (ADR-0018 §3: a booth cannot enumerate devices). The sender is excluded either way: a page does not hear its own input echoed.
3. **Decides what kind of payload it is.** An operation list is drawn; anything else is data and rides a `set` into the slot named by the event. Both shapes are legal on this wire and the renderer decides what it can do with them.
4. **Namespaces the slots.** A frame that states an `island` gets its slot names prefixed with it, so writing into another surface takes knowing its name on the page — a fact no booth is told. The island comes from the envelope, not from the event's spelling: an event says what happened (`ui:layout`), and only some names carry a booth segment.
5. **Sends one list per connection**, and handles the empty case honestly: an account with no screen awake has its frame held (`defer`) and handed over when one of its devices proves itself; a device address has no owner to hold it for, so that is a log line.

A program client rides the same event by a different leg: the data shape also goes to the peer connections the event addresses, as `{ev, args}` — the same event the renderer gets, minus the drawing.

## Consequences

- **One prefix route, not a table of names.** The venue subscribes to `ui:` rather than to a list it would have to keep in step with every emitter. A name nobody has written yet still reaches the page.
- **`ui:` is a marker, not a bypass.** Events are routed by the realm like any other; the prefix is what lets the venue tell a page's own vocabulary from an internal event when it decides what may go on the wire.
- **The engine never learns what a page is.** aura has no concept of sockets, devices or drawing; the venue is a subscriber with a table, and the table could be any other deployment's.
- **The gate is on the events, not on the act.** `auth: false` is a deliberate two-step: the venue accepts every `ui:` event and enforces identity when it delivers, because an event that arrives is already the realm's business.

## Tests

```
cargo test -p prism --test ui_leg
cargo test -p prism --test peer_leg
```

## Related records

- aura ADR-0057 — why receiving is a booth declaration and never a bare callback.
- aura ADR-0012 — routing and the dead-event ring.
- prism ADR-0018 — devices, users, and the reach a booth cannot compute.
- prism ADR-0019 — the page frame is a file, and a region is an address.
- gravity ADR-0020 — the other case: a turn's subscriptions.