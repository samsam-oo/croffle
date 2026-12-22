# 0012 — Security principles

- Status: accepted
- Date: 2026-12-19
- Deciders: project owner
- Note (2026-12-20): the owner directed that AI account credentials are
  never stored in PostgreSQL and live only in each CLI's own profile
  directory on a volume ([0021](0021-m6-cli-ai-engines-multi-login-and-streaming.md),
  proposed). Those files are not encrypted with an external key, so
  M6 does not meet "account tokens are encrypted at rest" for AI
  accounts. Whether this principle is amended for CLI-owned credentials
  or met by encrypting the volume is open; this ADR's text is unchanged.
- Note (2026-12-22): superseded in part by
  [0078](0078-one-engine-secret-key.md) (proposed; the owner approved its
  direction), only as an exception: when no `CROFFLE_SECRET_KEY` is set,
  the engine may keep a key it generated in a private file on its own
  disk, apart from the data encrypted with it. The text below is
  unchanged.

## Context

croffle is developed in a public repository. The engine is exposed on the internet ([0001](0001-product-scope-and-architecture.md)), controls computers through nodes, and stores credentials for AI accounts and chat channels ([0002](0002-engine-runtime.md), [0009](0009-channels-and-push.md)). Security retrofitted later is expensive and error-prone, so the basic principles are fixed now, before any code exists.

## Decision

- Public repository hygiene: no secrets, tokens, `.env` content, private host names, IP addresses, internal service names or customer data are ever committed.
- Authentication, input validation and permission boundaries are designed in from the start, not added later. This covers pairing and device keys ([0007](0007-pairing-and-authentication.md)), node scopes, and every message crossing the wire ([0003](0003-transport-and-wire-format.md)).
- Account tokens are encrypted at rest.
- The encryption key is supplied from outside the disk: through an environment variable, or injected by the OLLO platform on OLLO cloud VMs. The key is never stored in the repository or in plain files.
- Threat-model notes are kept in [../security.md](../security.md) and updated as the design changes.

## Alternatives considered

- Storing account tokens in plain files or in the database without encryption: rejected.
- Storing the encryption key on the same disk as the encrypted data: rejected; the key comes from outside the disk. A likely reason (not owner-stated) is that a disk or backup leak would expose both.

## Consequences

- The engine cannot decrypt account tokens without the external key. Likely implication (not decided): startup fails clearly when it is missing.
- Losing the key means re-authenticating accounts. Recommendation (not decided): document key handling for self-hosted users.
- Recommendation (not decided): reviews check every change for leaked secrets or internal data, since the repository is public.
- Recommendation (not decided): new features that touch nodes, accounts or external input add a threat-model note in [../security.md](../security.md).
- The repository's `SECURITY.md` describes how to report vulnerabilities; that process was not decided in this ADR.

## Open questions

- Encryption scheme and key rotation procedure.
- Automated secret scanning for the repository.
- Which stored credentials count as account tokens: AI account auth state on CLI volumes ([0002](0002-engine-runtime.md)), channel bot tokens ([0009](0009-channels-and-push.md)), or both.
- Engine behavior when the encryption key is missing at startup.
