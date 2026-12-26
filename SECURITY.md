# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` / `main` | Yes |

## Reporting a Vulnerability

**Please do not report security vulnerabilities through public GitHub issues or discussions.**

Use GitHub's built-in **Private Vulnerability Reporting** to submit a confidential report directly to the maintainers:

- **Preferred:** https://github.com/charanquartz/sigprobe/security/advisories/new
- **Fallback email:** `charan.velusamy@cqrtz.in`

Please include:
1. A clear description of the vulnerability and affected crate/component (`sigprobe-core`, `sigprobe-cli`, `sigprobe-gui`, `assets/99-sigprobe.rules`, or packaging).
2. Steps to reproduce or a minimal proof of concept.
3. Any potential impact (e.g., command injection in OpenOCD/shell invocation, unsafe udev rule permissions, dynamic library loading of `cheetah.so`, or malformed firmware image parsing).

## Response Timeline

- **Acknowledgement:** Within 72 hours.
- **Triage & fix target:** Critical/high issues are prioritized for an immediate patch release (`v0.x.y`).
- **Coordinated disclosure:** Once a fix is released, we will publish a GitHub Security Advisory crediting the reporter (unless anonymity is requested).

## Hardware & System Permissions Scope

- `assets/99-sigprobe.rules` grants `plugdev`/`dialout` group access strictly to supported debug probe USB VID:PIDs.
- `CHEETAH_LIB_PATH` loads a user-supplied native `cheetah.so` shared library via `libloading`; only point it to trusted vendor binaries.
