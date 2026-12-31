# 0396 — Build the engine from several crates

- Status: accepted
- Date: 2026-12-31
- Deciders: project owner
- Owner decision, 2026-12-31: split the single `croffle-engine` crate into
  several crates so that `cargo check`, clippy and test builds get faster,
  without any change in behavior, API, configuration or schema.
- Drafted for this change and not approved individually: the number of
  crates, their names and where the borders run.

## Context

`croffle-engine` was one crate of about 200,000 lines, and its integration
tests are another 115,000. Every edit had the compiler check all of it again,
and one compiler process of it needs 2 to 3 GB, so parallel work on this
repository waited for it. Its 33 top-level modules all depended on each other
in a cycle, so no part could be compiled alone.

## Decision

1. **The engine is seven crates in layers.** Each one may use only those
   listed before it in this table.

   | Crate | Directory | What it holds |
   | --- | --- | --- |
   | `croffle-engine-core` | `engine/crates/core` | database pool and migrations, devices and keys, event log, guard and risk rules, settings, HTTP helpers, pictures, text |
   | `croffle-engine-services` | `engine/crates/services` | the engine's secret key, nodes, MCP servers, integrations, password managers and the vault |
   | `croffle-engine-channels` | `engine/crates/channels` | the chat platforms and webhooks, their connections and rules |
   | `croffle-engine-records` | `engine/crates/records` | what is kept of chats, documents, skills, files |
   | `croffle-engine-ai` | `engine/crates/ai` | the vendor CLIs, accounts, models, prompts, compaction |
   | `croffle-engine-tools` | `engine/crates/tools` | the tools a turn calls and their approvals |
   | `croffle-engine` | `engine` | HTTP and RPC, running turns, conversations on channels, people, federation, notifications, connected apps, the binaries |

   `channels` and `records` do not use each other.
2. **`croffle-engine` stays the product.** It has the binaries
   `croffle-engine` and `croffle-channel`, the integration tests in
   `engine/tests`, and the public paths (`croffle_engine::…`), which it
   re-exports from the layers. The other crates are not published and are no
   API of their own.
3. **Each crate re-exports what it uses at its root**, so code names a module
   by the same path (`crate::events`, `crate::ai::tools`) in every crate.
4. **What a layer needs from above comes in as a trait or an argument**, not
   as a dependency: `services::Route` (which workspace a node belongs to),
   `ai::state::Chats` (reserving a chat for compaction) and
   `ai::tools::Engine` (`/manage` and `/friends`, which reach the whole
   engine). Handlers take the state of their layer: `Base`, `Services`,
   `AiState`, and `AppState` in the app. `AiState` and `AppState` dereference
   to `Services`, and that to `Base`.
5. **Migrations stay in `engine/migrations`** and are compiled into
   `croffle-engine-core`.
6. **Test helpers of one crate for another are behind the feature
   `testing`**, which only dev-dependencies turn on. A test that needs the
   whole engine lives in `engine/src/tests` or `engine/tests`.
7. **All of these crates are AGPL-3.0-or-later**, like the engine
   ([0010](0010-licensing-and-contributions.md)). No Apache-2.0 crate, in particular the node,
   may depend on them.
8. **Third-party versions are named once**, in `[workspace.dependencies]`.

## Alternatives considered

- **Fewer, larger crates** (for example a base and the rest): most edits are
  in the AI, the tools and the chats, which would still be compiled together.
- **One crate per module**: most of the modules used each other, and each
  border costs a public interface. Not evaluated in depth.
- **Moving the integration tests next to the layers**: they start the whole
  engine through its public API and stay as they are.

## Consequences

- An edit compiles its own crate and those above it. An edit in `core` still
  compiles everything, now in parallel.
- `cargo test -p croffle-engine` runs the unit tests of the app and the
  integration tests only. The unit tests of all layers run with
  `cargo test -p 'croffle-engine*'`; [quality.md](../quality.md) has the
  commands.
- Items that another layer uses are `pub` instead of `pub(crate)`, so the
  compiler no longer reports them once nothing uses them.
- The module path in log lines (`target`) names the crate, for example
  `croffle_engine_ai::ai::login` instead of `croffle_engine::ai::login`. The
  default log filter covers all of them.

## Open questions

None yet.
