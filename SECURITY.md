# Security policy

DATARESCUE analyses untrusted data and handles evidence, so reports are taken
seriously.

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | yes |

## Reporting a vulnerability

Please report privately — do not open a public issue for an exploitable bug.
Include: affected command or engine, the observed behaviour, the expected
behaviour, and a minimal sample if you can share one safely (synthetic bytes
only; never attach personal data). If no private channel is available in your
distribution, contact the maintainer of the copy you received directly.

You can expect an acknowledgement, a triage decision, and a fix or a documented
mitigation. Credit is given unless you ask otherwise.

## Scope

In scope:

- path traversal or escape from the recovery destination;
- writing to, or modifying, an analysed source;
- crashes, hangs or unbounded memory use from a crafted file or image;
- report output injection (HTML/JSON);
- bypass of the loopback-only API guard;
- chain-of-custody or hash verification being silently wrong.

Out of scope:

- opening recovered files in an application that is itself vulnerable;
- data loss caused by ignoring the "image the device first" rule;
- limits listed in `documentation/LIMITATIONS.md`;
- the HTTP API lacking authentication while bound to loopback (documented
  design: local single-user).

See `documentation/SECURITY.md` for the full model and threat table.
