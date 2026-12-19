# 0012 — Security principles

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner

## Context

croffle is developed in a public repository. The engine is exposed on the internet ([0001](0001-product-scope-and-architecture.md)), controls computers through nodes, and stores credentials for AI accounts and chat channels ([0002](0002-engine-runtime.md), [0009](0009-channels-and-push.md)). Security retrofitted later is expensive and error-prone, so the basic principles are fixed now, before any code exists.

## Decision

- Public repository hygiene: no secrets, tokens, `.env` content, private host names, IP addresses, internal service names or customer data are ever committed.
- Authentication, input validation and permission boundaries are designed in from the start, not added later. This covers pairing and device keys ([0007](0007-pairing-and-authentication.md)), node scopes, and every message crossing the wire ([0003](0003-transport-and-wire-format.md)).
- Account tokens (AI accounts, channel tokens) are encrypted at rest.
- The encryption key is supplied from outside the disk: through an environment variable, or injected by the OLLO platform on OLLO cloud VMs. The key is never stored in the repository or in plain files.
- Threat-model notes are kept in [../security.md](../security.md) and updated as the design changes.

## Alternatives considered

- Storing account tokens in plain files or in the database without encryption: rejected.
- Storing the encryption key on the same disk as the encrypted data: rejected; a disk or backup leak would expose both.

## Consequences

- The engine cannot decrypt account tokens without the external key; startup must fail clearly when it is missing.
- Losing the key means re-authenticating accounts; key handling must be documented for self-hosted users.
- Reviews of every change must check for leaked secrets or internal data, since the repository is public.
- Every new feature that touches nodes, accounts or external input needs a threat-model note in [../security.md](../security.md).
- Vulnerability reporting follows the repository's `SECURITY.md`.

## Open questions

- Encryption scheme and key rotation procedure.
- Automated secret scanning for the repository.
