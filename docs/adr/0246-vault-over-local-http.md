# 0246 — Vault over local HTTP

- Status: proposed
- Date: 2026-12-28
- Deciders: project owner (pending review)
- Owner direction: allow Vault over HTTP. The local address restriction
  and warning below are proposed.

## Context

A paired device on a trusted LAN can use the default HTTP deployment
for other settings but [0237](0237-vault-and-secure-forms.md) requires
HTTPS or loopback for Vault. The bundled HTTPS profile covers only
`localhost` on the engine computer.

## Decision

Supersede only the device transport rule in item 1 of 0237. Allow a
paired device to use `GET` and `POST` on `/api/vault` and
`/api/vault/requests` over HTTP when [ingress](0015-local-network-transport-and-ingress.md)
identifies a local client: loopback, private IPv4, IPv6 unique local or
link-local. Use the client address established by ingress, not the Host
name or the address of a trusted proxy. Public clients still require
HTTPS even with `CROFFLE_ALLOW_PUBLIC=1`. Keep device authentication,
`Host`, `Origin` and proxy checks.

On insecure HTTP pages, show the [credential warning](0084-integration-and-channel-credentials-over-http.md)
when entering item values, provider credentials or secure form answers.
Don't require confirmation. Keep exact HTTPS origins for saved sites and
live login matching, and same-origin HTTPS POST for website submission.

## Alternatives considered

- Keep the loopback exception alone: devices elsewhere on a trusted LAN
  would still need a separate TLS setup.
- Allow HTTP whenever ingress admits a device: enabling public access
  would also enable public HTTP for Vault.

## Consequences

Use HTTP only on a [trusted network](../security.md#local-network-transport).
Source rewriting or a tunnel can make outside traffic look local. Anyone
on the network path can alter the app or read device keys and credentials
in transit, including [Dashlane service device keys](../security.md#browsing-dashlane)
that contain the master password. Neither storage encryption nor HTTPS
at the destination website protects the connection to croffle.

## Open questions

None yet.
