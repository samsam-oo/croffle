# Security policy

## Supported versions

No released version has a security-support commitment yet. croffle is
pre-alpha. The owner-directed coordinated **1.0.3** engine/web/native
transport target (2026-12-31) is not a published-release or security-support
claim. It explicitly provides **no 1.0.2 compatibility or fallback**; see
the [upgrade guide](README.md#app-103-coordinated-upgrade).
Once supported releases exist, this section will list them.

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub private vulnerability
reporting:

1. Open the repository's **Security** tab.
2. Click **Report a vulnerability**
   (direct link: <https://github.com/samsam-oo/croffle/security/advisories/new>).

Do not open public issues, pull requests, or discussions for vulnerabilities.

## What to include

- A description of the issue and its potential impact.
- The affected component (engine, node, VM image, app, docs) and version or
  commit.
- Steps to reproduce, or a proof of concept.
- Any known mitigations or workarounds.
- Whether you would like to be credited, and under which name.

Do not include real secrets, tokens, or personal data in a report. Use
placeholders instead.

## Threat model

Security principles and threat-model notes live in
[docs/security.md](docs/security.md).
