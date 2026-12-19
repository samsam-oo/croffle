# 0010 — Licensing and contributions

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

croffle is open source, and the commercial goal is selling OLLO cloud VMs ([0001](0001-product-scope-and-architecture.md)). The engine is a network service, so a permissive license would let others run modified hosted versions without sharing changes. The node and the OLLO VM image are meant to be installed widely on users' machines and in images, where a permissive license lowers friction. The project is at a very early stage and does not yet have a process for reviewing outside contributions.

This is not legal advice.

## Decision

- The engine is licensed under AGPL-3.0. The root `LICENSE` file is the AGPL-3.0 text.
- The node and the OLLO VM image are licensed under Apache-2.0. The `node/` and `image/` directories will each carry their own Apache-2.0 `LICENSE` file when they are created; they do not exist yet.
- The croffle name and marks are protected separately from the code licenses.
- No Contributor License Agreement (CLA) for now.
- Early on, external contributions are not accepted.
- When contributions are opened, contributors must sign off their commits under the Developer Certificate of Origin (DCO).

## Alternatives considered

- Apache-2.0 or MIT for everything: not chosen for the engine; it would allow closed hosted forks.
- AGPL-3.0 for everything: not chosen for the node and image; it adds friction where wide installation is the goal.
- A CLA: not adopted now; DCO is lighter and enough once contributions open.

## Consequences

- The repository is mixed-license; every directory's license must be clear, and code must not move between engine and node/image without checking license compatibility.
- When `node/` and `image/` are created, their Apache-2.0 `LICENSE` files must be added at the same time.
- Without a CLA, relicensing later requires consent from contributors; until contributions open, this does not arise.
- Forks may use the code under its license but not the trademark.

## Open questions

- When external contributions will be opened.
- Trademark policy wording.
