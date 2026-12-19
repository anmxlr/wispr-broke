# Security policy

## Reporting

Use [GitHub private vulnerability reporting](https://github.com/anmxlr/wispr-broke-oss/security/advisories/new)
when the repository's **Security → Report a vulnerability** option is available.
If it is unavailable, open an issue titled **Request for a private security contact**
without exploit details, private recordings, credentials, or personal data. A
maintainer can establish a private channel before you share the report.

Include the affected version/commit, Windows version, reproduction steps, impact,
and a minimal synthetic example. Review and redact logs before sharing them.
Do not test against other people's systems or publish sensitive data in an issue.

The project is pre-1.0. Security fixes target the current main branch and latest
release. Older releases do not have a maintenance commitment or response SLA.

## Boundaries

- Audio, transcripts, model paths, clipboard contents, and recordings are sensitive.
- Model inference runs locally. Downloading models and opening external links use
  the network. The separate cleanup server listens on loopback with a generated
  API key; it must not be exposed to a public interface.
- Tauri commands are restricted to the local Settings window. Review capability,
  CSP, file-serving scope, and URL changes carefully.
- Uploaded WAVs and GGUFs are external inputs. Use trusted model and engine sources.
- Windows may prevent insertion into elevated apps. Do not disable Windows security
  protections to work around this.

CI uses read-only default permissions, pinned Actions, checksum-pinned scanners,
and no model or personal-data credentials. Dependency checks run against both Rust
graphs and npm. Gitleaks scans Git history and source with redacted output.

See [privacy](docs/PRIVACY.md) and the [release checklist](docs/RELEASING.md).
