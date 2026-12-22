# Security Policy

## Supported Versions

Security fixes are applied to the latest minor/patch release on `main`:

| Version | Supported |
| --- | --- |
| `0.2.x` | Yes |
| `< 0.2.0` | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report them privately using **GitHub Security Advisories** (`Security` tab -> `Report a vulnerability` on this repository).

Please include:
- A clear description of the issue and affected component.
- Steps to reproduce or a minimal proof of concept.
- Your OS, compositor version (Niri), and `evoker --version` output.

You can expect an initial acknowledgment within 72 hours. Once validated, a fix will be prepared and released as a patch version.

## Security Scope

Areas of particular sensitivity in Evoker Shell:
- **Native lockscreen (`ext-session-lock-v1` + PAM):** Authentication bypass, credential handling in memory, and lock state recovery across suspend/resume.
- **IPC Unix socket (`evoker ctl`):** Socket file permissions and command validation (must remain scoped to the current user runtime directory).
- **Desktop entry execution (`desktop_entries.rs`):** Safe argument parsing without shell injection when launching `.desktop` applications.
- **Installer and SDDM scripts (`scripts/`):** Privilege boundaries when writing to `/etc/sddm.conf.d/` or `/usr/share/sddm/themes/`.
