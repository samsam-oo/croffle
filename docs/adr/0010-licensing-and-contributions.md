# 0010 — Licensing and contributions

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Clarification (2026-12-19): the decision above names AGPL-3.0 without a
  version policy. The project owner has since confirmed
  AGPL-3.0-or-later for the root, the engine, the shared schema (`proto/`),
  and the web app (`web/`). This does not change the license family or the
  original decision. The node stays under Apache-2.0 and does not link
  root-licensed code ([0014](0014-m1-workspace-and-tooling.md)).
- Note (2026-12-20): the owner overrode the earlier opt-in answer for the
  third-party AI CLIs (question 19): the engine image an operator builds
  on their own machine now installs the pinned, checksum- or
  signature-verified Codex CLI (Apache-2.0 with bundled third-party
  components) and Claude Code CLI (proprietary) by default. Such an image
  is private to that operator and is never pushed, published, or shared;
  licensing stays clean because croffle does not redistribute either
  CLI. The VM image export, which is redistributed, builds with both
  CLIs off. See the proposed
  [0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md) item 1.
  The decision below is unchanged.
- Note (2026-12-27): [0227](0227-first-run-ai-clis.md) (proposed)
  supersedes the private-image approach above. Operators download the
  CLIs at first startup. Neither CLI is redistributed.

## Context

croffle is open source, and the commercial goal is selling OLLO cloud VMs ([0001](0001-product-scope-and-architecture.md)). The engine is a network service. The node and the OLLO VM image are installed on users' machines and in images. The project is at a very early stage.

This is not legal advice.

## Decision

- The engine is licensed under AGPL-3.0. The root `LICENSE` file is the AGPL-3.0 text.
- The node and the OLLO VM image are licensed under Apache-2.0. The `node/` and `image/` directories will each carry their own Apache-2.0 `LICENSE` file when they are created; they do not exist yet.
- The croffle name and marks are protected separately from the code licenses.
- No Contributor License Agreement (CLA) for now.
- Early on, external contributions are not accepted.
- When contributions are opened, contributors must sign off their commits under the Developer Certificate of Origin (DCO).

## Alternatives considered

- Apache-2.0 or MIT for everything: not chosen for the engine. A likely reason (not owner-stated) is that a permissive license would allow closed hosted forks of a network service.
- AGPL-3.0 for everything: not chosen for the node and image. A likely reason (not owner-stated) is that a permissive license lowers friction for wide installation.
- A CLA: not adopted now; DCO sign-off was chosen for when contributions open. No reason was owner-stated.

## Consequences

- The repository is mixed-license. Recommendation (not decided): keep each directory's license clear and check license compatibility before moving code between engine and node/image.
- When `node/` and `image/` are created, their Apache-2.0 `LICENSE` files must be added at the same time.
- Likely implication (not legal advice): without a CLA, relicensing later would need consent from contributors; until contributions open, this does not arise.
- The trademark is handled separately from the code licenses; what forks may do with the name and marks depends on the open trademark policy.

## Open questions

- When external contributions will be opened.
- Trademark policy wording.
