# ADR 0025: A leg that falls behind is closed, not quietly served a subset

Status: accepted
Date: 2026-12-08
Repo: prism

## Context

A page's answer is a LIST of operations (`create`, `set`, `append`, `remove`, `move`, `patch`, `drop`), and the renderer applies them in the order it receives them (fluxen `Content`). The list is a script: a `move` counts positions on the list the previous operations left behind, a `patch` addresses a path inside the node the preceding `create` built. Missing one op does not degrade the picture — it leaves a hole no later frame can repair, because no later frame knows what was skipped.

The renderer leg had one writer per connection (that part was right) but an UNBOUNDED queue in front of it. A renderer that stopped reading therefore did not fail: the venue kept accepting operations for it, holding them in memory for as long as the process lived, and the page silently fell further and further behind the state the venue had already drawn.

## Decision

**One bounded queue per renderer, one writer, and overflow closes the connection.**

- `FRAME_QUEUE = 64` action lists. A page turn, a field patch and a row delta are one list each, so this is dozens of interactions of headroom: a leg past it is not slow, it is gone.
- On overflow the venue flips the connection's `kill` watch; the writer breaks out of its `select`, closes the socket, and the read half ends the connection. Nothing is dropped out of the middle of a plan — the whole leg ends, which the page can see.
- There is no resync protocol, and this ADR does not add one: the venue's state is not a stream to replay but a drawing derived from facts, so a page that reconnects gets a fresh `ui:location` and a fresh tree. Repairing a half-applied script would be inventing a second, weaker source of truth.

## Consequences

- Memory is bounded by `FRAME_QUEUE × (connections)` instead of by how long a stuck renderer has been stuck.
- A stalled or wedged renderer becomes visible: `prism: renderer … fell 64 frames behind; closing the leg`, then a closed socket on the page's side instead of a live-looking stream that no longer matches the venue.
- `crates/prism/src/ui.rs::delivery_tests` pins the policy: the queue takes what fits, refuses the next list whole, and fires `kill` — the queue is not silently pruned.
- The remaining open item is not in this file: per-instance causal order across the two writers (an action list and a pre-encoded transport frame) is preserved by construction inside `tx`, and the transport frame is a reply to a request the page made, not part of a drawing script.