# 0245 — Live Dashlane logins

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: support Dashlane alongside 1Password. The reader,
  installer and grant rules below are proposed.
- Proposed amendment, 2026-12-30: [0334](0334-all-bots-for-the-vault.md) lets
  a connection be on "All", bots created later included.

## Context

Someone with logins in Dashlane should be able to choose one in a secure
form without copying passwords into croffle. Dashlane's [non-interactive
device](https://cli.dashlane.com/personal/devices) can work with the
user's computer off, but its credentials include the master password.

## Decision

1. Extend [0239](0239-one-cli-installer.md) with the official Dashlane
   CLI, installed by default with an independent opt-out. Offer `dcli` on
   Linux `amd64` and `arm64` readers with seccomp. Block access to the
   session and kernel keyrings. Keep installation separate from authentication.
   Use a dedicated account with limited contents. Store the service device
   keys in Vault, not in deployment settings.
2. Extend only the live lookup in [0243](0243-onepassword-connection-grants.md)
   to Dashlane. Present logins as one vault. Permit paired devices and
   authorized bots to look up names and field metadata on demand. An exact
   allowlist blocks all browse actions except a connection test. It
   still permits an operator check of an allowed field. Don't reuse custom `dcli`
   grants or extend the automatic grants for old 1Password links.
3. Extend [0244](0244-live-onepassword-logins-in-secure-forms.md) to both
   providers. Match the exact HTTPS origin, not a bare domain. Offer a
   compatible login for one explicit submission in private direct chat.
   Recheck the selection before use. No saved Dashlane references,
   unattended submission, sync or import into croffle.

## Alternatives considered

- Reusing an interactive desktop profile would depend on its sign-in
  state and risk changing credentials in the user's OS keychain.
- Linking individual fields would introduce a second grant mechanism
  and leave new logins out of searches.

## Consequences

The [reader host](../security.md#browsing-dashlane) must be trusted with
all account contents. Even a connection test can produce the entire
list of decrypted logins in the worker. A fresh CLI database per call
costs time, space and network access. Large accounts can exceed reader
limits. A site session can outlast a single submission. See [setup and
rotation](../../README.md#external-providers) and [verification
limits](../../CONTEXT.md#current-status).

## Open questions

None yet.
