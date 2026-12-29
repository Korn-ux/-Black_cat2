# Code signing policy

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

This policy covers the official Windows installers built and published for **Black Cat** (`Korn-ux/-Black_cat2`).

## What is signed

Only Windows release installers built by GitHub Actions from tagged commits on this public repository are submitted for signing:

- NSIS installer (`.exe`)
- WiX installer (`.msi`)

Third-party binaries and upstream libraries are not signed with the project's certificate.

## Build provenance and approval

- Every signed release is built strictly on GitHub-hosted runners from a tagged commit (`v*`) using `.github/workflows/build-installer.yml`.
- Every signing request requires manual approval in SignPath before the certificate is applied.
- Existing unsigned releases published before SignPath enrollment remain clearly unsigned.

## Team roles

- **Committers and reviewers:** `@Korn-ux` (changes from others are reviewed via pull request before merging).
- **Approvers:** `@Korn-ux` (reviews the tagged commit, workflow run, and artifacts before manually approving signing).
- Two-factor authentication (2FA) is required on both GitHub and SignPath for all accounts with commit or approval access.

## Privacy and security

- **Privacy policy:** See [PRIVACY.md](PRIVACY.md).
- **Security policy:** See [SECURITY.md](SECURITY.md).
- **Uninstall support:** Installed builds can be uninstalled cleanly via Windows Settings / Control Panel.

## Verifying a signed download

After signing is active, verify downloaded installers in PowerShell:

```powershell
Get-AuthenticodeSignature ".\Black Cat_<version>_x64-setup.exe" | Format-List Status, SignerCertificate
```

`Status` should be `Valid`, and the signer certificate should be issued to `SignPath Foundation`.
