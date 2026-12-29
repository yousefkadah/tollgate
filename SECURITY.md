# Security policy

Tollgate decides what AI agents are allowed to change, so security reports get priority.

## Reporting a vulnerability

Please do not open a public issue. Report privately through GitHub's **Report a vulnerability** button on the repository's Security tab (private vulnerability reporting).

Include what you found, how to reproduce it and what an attacker could do with it.

## What happens next

1. Within 3 working days, you get an acknowledgement.
2. Within 10 working days, you get our assessment and a target date for a fix.
3. We fix it in a private fork attached to the advisory, and you're welcome to review the fix there.
4. We publish the advisory with the fixed release, request a CVE through GitHub, and credit you unless you'd rather not be named.

Please keep the details private until the fix is released, or for 90 days after your report, whichever comes first. If a fix needs longer, we'll agree a date with you.

## Scope

Especially welcome:

- Ways for an agent to change protected paths, escape the sandbox or reach the network
- Ways to deliver a change that differs from the one approved
- Ways for an API token or agent to approve, change rules or read secrets
- Journal or evidence tampering that verification does not detect
- Ways to get somebody's access, or a secret, out of [Tollgate's sign-in server](https://github.com/yousefkadah/tollgate/tree/main/sign-in-server)

See [docs/THREAT-MODEL.md](docs/THREAT-MODEL.md) for the threats Tollgate is designed against.

## Verifying a release

Each release archive and its `SHA256SUMS` file carry a SLSA build provenance attestation, signed through Sigstore by the workflow that built them. Check one before running it:

```sh
gh attestation verify tollgate-v1.3.0-x86_64-unknown-linux-gnu.tar.gz --repo yousefkadah/tollgate
```

The images a release publishes, for the server and the agents, carry the same attestation. Check one by its digest, as given in the release notes:

```sh
gh attestation verify oci://ghcr.io/yousefkadah/tollgate/agent-codex@sha256:… --repo yousefkadah/tollgate
```

The evidence Tollgate issues for each delivered change is described in [docs/EVIDENCE.md](docs/EVIDENCE.md).

## Supported versions

The latest 1.x release gets security fixes, and any 1.x updates to it ([docs/STABLE.md](docs/STABLE.md)). The betas and v0.1.0 don't get them.
