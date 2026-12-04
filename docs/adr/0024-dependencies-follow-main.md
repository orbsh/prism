# 0024 — Dependencies follow main; the dev tree is not a shape

> **Languages:** [English](0024-dependencies-follow-main.md) (primary) · [中文](0024-dependencies-follow-main.zh-CN.md)

**Status:** Accepted (2026-12-04)

## Context

This repo's manifest named its siblings by path: `aura-booth = { path = "../../../aura/crates/booth" }`, the same for aura's engine, config and realm, gravity's booth, effector's three crates, fluxen's `content` and krystallizer's `mem-server`. Ten dependencies, one reason — every one of those repos sits next door on the machine where this code is written.

Path dependencies describe the WORKBENCH. A build with one in it can only succeed on a machine that has the siblings checked out at those exact relative paths, and it silently reads whatever the working tree happens to contain — including another person's uncommitted edits. There is no rev to name, so nothing records which upstream the build was against.

The bill arrived on 2026-12-04. `cargo build -p prism` failed with `expected effector_protocol::Frame, found a different effector_protocol::Frame` and `expected aura_engine::Engine, found a different aura_engine::Engine`: prism's path deps made one copy of each crate, while `gravity-booth` — itself reached over git — pulled a second copy of aura through its own manifest, and aura pulled a second effector. Two copies of one crate is not a version skew that a lock can fix. It is what a graph looks like when its edges are written in two different dialects.

## Decision

**RULING — every cross-repo dependency names a repository and a branch: `{ git = "https://github.com/orbsh/<repo>", branch = "main" }`. No path dependencies, no pinned revisions in a manifest. The working tree is how the code is edited, never how it is built.**

### 1. One dialect for the whole graph

A dependency is `git` in every manifest of every repo in `~/world` — the rule aura, effector, gravity, krystallizer and mudra already followed. It gives the resolver one identity per crate, so a sibling reached directly and the same sibling reached through a third repo are one package, one type, one `Engine`.

### 1a. A repo that is consumed over git must itself be consumable over git

The rule is transitive and it is not free to adopt: converting this manifest surfaced two siblings who could not be read from main at all. `gravity-booth@main` named `induction-guest` by path, so `cargo` could not resolve the package from the gravity repository (`no matching package named induction-guest found`). gravity's deps on induction and krystallizer became git in the same pass; krystallizer, fluxen, induction and schematic already were.

None of it can be worked around from the consumer's side. A `[patch."https://github.com/orbsh/induction"]` does not help, because a patch replaces a package reached from a SOURCE and a path dependency has none: it is resolved inside the gravity checkout (`…/git/checkouts/gravity-*/crates/booth/../../../induction/…`) and fails there. The only consumer-side move is to patch the whole intermediate crate to its working tree, which is a verification step, not a fix.

The lesson for any repo in this family: a path dependency to a sibling is not private any more the moment someone consumes you over git — it is a dependency that only exists on the machine that wrote it, and the consumer's failure names your crate.

### 2. Upstream moves when it moves

`branch = "main"` means the lock records today's commit and `cargo update` moves it. There is no second mechanism to bump: a change lands upstream, the next `cargo update` takes it, and a build that breaks is a real incompatibility with main rather than an accident of whose working tree was dirty. Pinning a revision is reserved for the case where main itself is not buildable — a temporary act with a date, not a shape.

### 3. Verifying an unpushed sibling takes a patch that is never committed

The one thing git dependencies cannot do is build against a sibling's uncommitted change. That case uses

```toml
[patch."https://github.com/orbsh/aura"]
aura-engine = { path = "../aura/crates/engine" }
```

— written for the verification, removed before the commit that ends it, and never part of the committed manifest. The patch is a temporary dialect, and naming it here is the point: the failure above happened because a temporary dialect had become the standing one.

### 4. The cost, stated

A change that spans repos needs its upstream pushed before the downstream can build — `push`, then `cargo update -p <crate>`, in that order. CI therefore needs nothing but `cargo build --locked`: no sibling checkout, no setup step, no fetch of a repo the manifest only implied.

## Consequences

- **The build is reproducible from the manifest alone.** A fresh clone of prism with network access builds; it needs nothing from `~/world` but itself.
- **A sibling's local edit is invisible until it is pushed.** That is the intended reading of "the repository is the dependency": the thing being depended on is what main says, not what a directory says.
- **A duplicated crate is now a manifest error**, not a mystery: one URL, one branch, one package.
- **The workspace still uses `path` for its own members.** `prism-protocol` is not a dependency of this product; it is part of it.

## Related records

- effector ADR-0007, score ADR-0001 — the seam this repo's deps are pulled through.
- `docs/PLAN.md` — where the milestones and the dependency shape sit in the index.