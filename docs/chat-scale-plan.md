# Chat streaming capacity — proposal for the prism + aura path

**Status:** Proposal (not accepted, not implemented). Written 2026-12-16.
**Scope:** the view path a chat turn takes from `gravity` through `aura` to `prism`'s `/channel` socket. It does not propose a chat protocol, a new client model, or multi-node sharding.

## What limits a chat today

The connection plane is not the first limit. `serve` accepts every connection on one tokio multi-thread runtime; each `/channel` leg has one writer task and a bounded `FRAME_QUEUE = 64` action lists, and a leg that falls behind is closed rather than served part of a script (prism ADR-0025, `crates/prism/src/ui.rs::deliver`). Device identity and tokens persist in okm, so a reconnect recovers the device instead of losing it with the socket. The repo has no benchmark of connection count, but the structure has a fixed memory ceiling per connection and does not serialize on a Python event loop.

The hot path for a streaming answer is the UI event pipeline, and it currently has three serial costs.

1. **One durable MQ event per model chunk.** `gravity`'s `stream_answer` calls `emit` once per provider delta: `Out::View` emits a `ui:turn` patch frame, and `Out::Data` emits the named delta event (`gravity/crates/booth/src/bin/turn.rs`). `aura` appends every durable event as an MQData row, advances the queue watermark/count reduces, writes a cursor after each consumed job, and runs queue compaction on the emit path (`aura/crates/realm/src/events.rs`, `aura/docs/adr/0014-persistent-event-queue.md`). At chat scale this turns token streaming into a disk-write workload.
2. **One singleton, queued renderer consumer.** `prism` registers the renderer as an ordinary aura booth with `event: "ui:*"`, `RouteResolution::Singleton`, `wildcard: true`, `delivery: Delivery::Durable` and `Concurrency::Queued` (`crates/prism/src/ui.rs::register_renderer`). Every UI event for every user is drained by that one instance, one job at a time. When a pass finds no backlog the consumer parks for 50 ms (`crates/realm/src/instance.rs`), so streaming chunks are delivered in bursts at roughly that cadence while still costing one durable row and one job each. More aura cores and more prism worker threads do not parallelize this queue.
3. **Fan-out scans every live connection.** `forward` locks the `UiConns` table and walks `conns.values()` for every event, testing `reached()` on each entry, even when the emit addresses one `device` or one `user` (`crates/prism/src/ui.rs::forward`). ADR-0017 accepted this because connection counts were assumed to be machine-scale small. With many connections, every single-device frame costs a full-table scan under one mutex.

The result is a capacity formula of the form `concurrent active answers = renderer UI events per second / frames emitted per answer per second`. The renderer is one serial queue and every frame is currently durable, so this number cannot be derived by multiplying prism's cores or aura's worker threads. It has to be measured with the event path in place.

Nothing here says the model provider is not the first limit for small deployments. Provider concurrency and rate limits still bound how many answers can be in flight; the points below remove the platform's own ceiling so that provider limits are reached first.

## Optimization 1 — coalesce view chunks in gravity

For `Out::View` only, accumulate provider deltas in the turn and flush them as one `ui:turn` emit on a fixed cadence, starting at 50 ms, or when an accumulated size bound is reached. A flush appends the accumulated text with one `patch`; the first flush still creates the assistant bubble once, and the last flush happens before `ui:turn.done`. A stop boundary flushes or drops the current accumulation according to the existing cancellation contract, never emitting the same delta twice and never losing the final text.

`Out::Data` keeps its current per-envelope delta unless the data contract's owners agree to coalesce too. The view path is where frames become DOM patches and where a 50 ms cadence is already faster than a reader can perceive; a raw-delta consumer may have its own reason for every provider envelope.

Acceptance:

- The concatenation of the emitted view patches equals the provider's final answer for a multi-chunk stream, including tool rounds.
- One answer produces frames at the flush cadence, not one frame per provider delta.
- `ui:turn.done` always follows the final flushed patch; a failed turn never leaves a patch after its error frame.
- A stopped turn does not emit deltas after the stop boundary; the partial answer already shown stays consistent.

This is the cheapest change and should land first: it cuts durable rows, renderer jobs and socket frames per answer by the ratio of provider chunk rate to flush rate without changing aura or prism.

## Optimization 2 — move the renderer route to the transient tier

Aura ADR-0058 defines a transient delivery class and session residency; the delivery class and session residency are landed per `aura/docs/PLAN.md`, while prism's renderer declaration still says `Delivery::Durable`. A transient UI emit enters the addressed instance's queue without writing MQData, a cursor, or a replay row: at-most-once, ordered per instance, with a miss counted as a shed.

Before prism switches the `ui:*` route, two rulings are needed:

- **Transient wildcards.** ADR-0058 explicitly leaves wildcard subscriptions on transient routes undecided; the renderer route is a wildcard. Either rule that transient wildcards expand and deliver like exact transient routes, or give the renderer a concrete set of transient subscriptions; the plan cannot silently assume one.
- **A shed must not leave a page half-applied.** A frame is an ordered script; dropping a middle patch and delivering later patches produces a hole that later frames cannot repair (the same reason prism ADR-0025 closes a lagging leg). A transient queue shed is recorded in the dead ring, but the renderer is the only party that knows which connections an event addressed. Decide whether a renderer delivery shed closes the addressed legs, marks a gap the venue turns into a redraw, or whether the renderer's transient queue is sized and its shed policy is strict enough that this cannot happen silently.

Acceptance:

- UI frames no longer add MQData rows or cursor writes; the event-plane store stops growing with chat frames.
- Ordering per device is unchanged: patches for one turn arrive in emit order and no patch is applied after its turn is done.
- No renderer shed is invisible to the affected connection: every missing script segment ends in a closed leg or a full redraw, never in a half-applied page.
- A reconnect still gets the truth: the connection event asks the application for a fresh layout, and a redraw does not depend on replaying UI frames.

## Optimization 3 — index fan-out by address in prism

Keep the connection table as the one owner of live legs, and add secondary indexes `device -> connection ids` and `user -> connection ids` beside it. Register, logout, login and disconnect update the table and both indexes under the same lock so the resolved user on a connection and the user index cannot disagree. A `Reach::Device` emit addresses only that device's entries; a `Reach::User` emit addresses only that user's entries; an unaddressed emit still walks all connections, which is the semantically required broadcast.

The sender exclusion, the rule that a booth cannot enumerate devices, and the deferral of a `user` frame with no awake screen stay where they are. Only the lookup changes from O(live connections) to O(addressed connections).

Acceptance:

- A single-device emit's table work does not grow with the number of idle connections; a benchmark records the before/after cost at two different connection counts.
- Address resolution is still server-side at every uplink; a connection's user changing on login moves it between index buckets without a window where an emit reaches the wrong bucket.
- Revocation and disconnect remove every index entry; a closed leg never remains addressable.
- A full broadcast still reaches every eligible connection and still excludes the sender on a direct address.

## What waits for measurements, not for this pass

Multi-node sharding is out of scope. Aura's partition document places the shard map and cluster routing in Phase 5, which is not implemented; today the engine scales vertically across tokio threads for independent keys, not by adding nodes. Splitting the connection plane across processes or nodes needs a shard map, a per-shard renderer, and a routing authority that does not exist. It becomes worthwhile only after the single-node path above is measured and the renderer is no longer the first ceiling.

The per-key ordering rule also stays: chat rooms and sessions must pick a key whose serialized unit is the right size. A globally shared singleton is a deliberate serial bottleneck; different rooms or users must not collapse into one instance key.

## Baseline to measure before choosing targets

Follow the method in `reflux/docs/PERF.md`: measure the real event path, not a microbenchmark of the frame struct. At minimum record:

- UI events per second through `aura`'s renderer, durable and transient, with the CPU time per event and the p50/p95 emit-to-socket latency.
- Concurrent active streaming answers at 10, 20 and 50 chunks per second provider cadences; compare per-chunk emission with coalesced emission at the chosen flush cadence.
- `forward` cost per single-device emit at two live-connection counts, isolating the O(connections) scan.
- Idle connection memory and file-descriptor count, so connection capacity is known rather than assumed.
- Reconnect and redraw cost while a streaming answer is in flight, to verify that closing a slow or shed leg recovers without leaking a turn or a renderer entry.

Do not set user-count targets before those numbers exist. The useful target is relative: after Optimization 1 and 2, per-answer UI cost is bounded by the flush cadence and independent of provider token rate; after Optimization 3, single-device delivery cost is independent of total idle connections.

## Work split by repository

- **gravity:** coalescing in `crates/booth/src/bin/turn.rs` (`stream_answer`, `frames_chunk`), covered in `crates/booth/tests/turn_booth.rs`. No data-event contract change unless explicitly ruled.
- **aura:** rule transient wildcards and implement what that ruling requires; if session residency is needed for the UI booths, verify it is exposed on the declaration path used by prism. Update the landed status in ADR-0058 / PLAN as the gaps close.
- **prism:** move the renderer route from durable to transient after the ruling; add the device/user fan-out indexes in `crates/prism/src/ui.rs`; add the baseline harness and tests for address, deferral, logout/login index movement, and shed visibility. Record the changed decisions in ADR-0017/0023/0025 or a successor.
- **docs:** this plan is the cross-repo index; ADRs remain the ruling record. Reflux's `PERF.md` is a method reference for the benchmark, not a claim about this stack.

## Explicit non-goals

- No change to the fluxen wire or to the page tree; a page still draws from facts on connect and has no replay log.
- No middle-drop plus stale redraw on prism legs; a lagging leg still closes (prism ADR-0025).
- No durable-event change for non-UI events; the transient tier is opt-in per receive declaration.
- No multi-node aura shard map in this pass.
- No promise of a user count from core count alone.
