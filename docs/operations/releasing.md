---
type: runbook
title: Releasing the Tearoom binary
description: The public artifact contract, installation checks, and rollback boundary for Tearoom binaries.
resource: .github/workflows/release.yml
tags: [runbook, release, artifacts, security, rollback]
timestamp: 2026-12-15
---

# Releasing the Tearoom binary

GitHub Releases distributes the source and binary artifacts from this
repository. A binary is not a secrecy boundary: it can be reverse-engineered,
so it must contain no credentials, private endpoints, or other secrets.

## Artifacts

The [release workflow](../../.github/workflows/release.yml) packages the
`tearoom` CLI (including the built-in `tearoom server` Web UI gateway with
embedded `app/dist/`) and the self-contained macOS desktop app (`Tearoom.app`
inside a `.dmg`). Use the [source builds](building.md) for Linux desktop builds.

Each versioned release carries four CLI platform archives, two macOS desktop
DMG installers, `SHA256SUMS`, and `tearoom_vX.Y.Z_sbom.spdx.json`:

```text
tearoom_vX.Y.Z_darwin_amd64.tar.gz   tearoom_vX.Y.Z_darwin_arm64.tar.gz
tearoom_vX.Y.Z_linux_amd64.tar.gz    tearoom_vX.Y.Z_linux_arm64.tar.gz
Tearoom_vX.Y.Z_darwin_amd64.dmg      Tearoom_vX.Y.Z_darwin_arm64.dmg
```

Each CLI archive contains the `tearoom` binary, root `LICENSE`, and
deterministic `THIRD_PARTY_NOTICES`. Each macOS `.dmg` contains an ad-hoc
signed `Tearoom.app` (bundling both `tearoom-app` and the matching `tearoom`
CLI under `Tearoom.app/Contents/MacOS/`, plus `LICENSE` and
`THIRD_PARTY_NOTICES` under `Contents/Resources/`) alongside an `/Applications`
symlink so desktop users do not need a separate CLI or toolchain install. The
notices and SPDX document come from the Cargo dependency graph. Missing license
text fails packaging. Windows is not supported for concurrent workspace access:
its current lock implementation does not provide a safe cross-process primitive.

Because macOS `.dmg` releases are ad-hoc signed (not Apple-notarized), macOS
Gatekeeper may block a direct browser download on first launch. Use
[`install.sh`](../../install.sh) (`--desktop` or `--all`), or clear quarantine
after dragging `Tearoom.app` to `/Applications`:

```bash
xattr -cr /Applications/Tearoom.app
```

The binary reports its build identity and storage compatibility:

```text
tearoom version=<version> commit=<sha> store-format=6
```

## Install a pinned release

For one-line installation with automatic `SHA256SUMS` verification (and macOS
quarantine handling for the ad-hoc signed desktop app), use
[`install.sh`](../../install.sh):

```bash
# CLI only (macOS / Linux)
curl -fsSL https://raw.githubusercontent.com/williamfzc/tearoom/main/install.sh | sh -s -- --version vX.Y.Z

# macOS Desktop app (bundles tearoom CLI inside Tearoom.app)
curl -fsSL https://raw.githubusercontent.com/williamfzc/tearoom/main/install.sh | sh -s -- --version vX.Y.Z --desktop

# Both CLI in PATH and macOS Desktop app
curl -fsSL https://raw.githubusercontent.com/williamfzc/tearoom/main/install.sh | sh -s -- --version vX.Y.Z --all
```

Or download and verify the archive manually (for example, on macOS ARM64):

```bash
version=vX.Y.Z
artifact=tearoom_${version}_darwin_arm64.tar.gz
base_url="https://github.com/williamfzc/tearoom/releases/download/$version"
curl --fail --location --output "$artifact" "$base_url/$artifact"
curl --fail --location --output SHA256SUMS "$base_url/SHA256SUMS"
grep "  $artifact$" SHA256SUMS | shasum -a 256 --check -
tar --extract --gzip --file "$artifact"
```

Verify the checksum before installing the binary. Pin the version for
reproducible installation and rollback; GitHub's latest release is a mutable
convenience, not a version pin. Public download requires a public repository.

## Publish and verify

Run `make check` before creating a release tag. The checked-in
[`Release` workflow](../../.github/workflows/release.yml) runs it again when a
version-shaped `v` tag is pushed; packaging validates strict semantic versions.
Each target is built twice on a native runner, and the archives are compared.
The assembly step verifies archive contents and architecture, checksums, and
SPDX data before creating a GitHub draft release. It uploads the assets,
downloads and checks them again, runs the downloaded Linux AMD64 binary's
`--version`, then publishes the draft. It checks that the remote tag resolves to the
verified commit before creating and publishing the draft; tag protection is
still needed to prevent a change between a check and publication. Prerelease
tags are marked prerelease.

The workflow uses the built-in GitHub token with `contents: write` only for the
release job. It refuses to create a release if one already exists for the tag;
it does not overwrite assets. A failed run may leave a draft: inspect the
draft and its assets before deciding how to recover. Release immutability can
be enabled in GitHub repository settings; without it, a repository maintainer
can modify or delete release assets. No R2 credentials are needed.

The local entry points are `make release-target`, `make release-desktop`,
`make package`, `make package-check`, and `make release-check`.
`release-target` builds a CLI archive and Cargo metadata; `release-desktop`
builds a self-contained macOS `.dmg` with `tearoom` bundled inside
`Tearoom.app`; `package` assembles all four CLI targets and two macOS DMGs and
writes checksums and SPDX. `package-check` compares two assembled directories.
Treat a release as complete only after the tagged workflow and downloaded
artifact verification succeed. The tagged `v0.2.0` run (2026-11-14) proved
the workflow end to end; the evidence row lives in
[../evaluations.md](../evaluations.md).

The single user workspace directory (`~/.tearoom` / `TEAROOM_HOME`, or
`.tearoom` in pre-cutover releases) is the trust domain, and `TEAROOM_ACTOR`
is only a default author name, not a credential. See
[domain concepts](../domain/concepts.md).

## Rollback

Use a previously verified release rather than overwriting a published version.
Storage formats are gated explicitly (`store.json` with `format: 4` in
pre-cutover releases, `tearoom.sqlite` `PRAGMA user_version = 6` after the
[Format-6 cutover](../architecture/status.md#format-6-cutover)); an older
binary does not read a newer layout. Before a storage-changing release,
preserve the operator-owned data snapshot needed by the prior binary. To roll
back after cutover, use the matched prior binary and restore its matching
pre-cutover snapshot.

See [status and clean-break migration](../architecture/status.md).
