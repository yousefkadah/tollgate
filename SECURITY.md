# Security policy

Tollgate decides what AI agents are allowed to change, so security reports get priority.

## Reporting a vulnerability

Please do not open a public issue. Report privately through GitHub's **Report a vulnerability** button on the repository's Security tab (private vulnerability reporting).

Include what you found, how to reproduce it and what an attacker could do with it. You will get an acknowledgement within 3 working days and a plan within 10.

## Scope

Especially welcome:

- Ways for an agent to change protected paths, escape the sandbox or reach the network
- Ways to deliver a change that differs from the one approved
- Ways for an API token or agent to approve, change rules or read secrets
- Journal or evidence tampering that verification does not detect

See [docs/THREAT-MODEL.md](docs/THREAT-MODEL.md) for the threats Tollgate is designed against.

## Supported versions

Tollgate is pre-release. Fixes land on `main` only until the first release.
