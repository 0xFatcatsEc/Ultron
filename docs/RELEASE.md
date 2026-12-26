# Ultron Release Checklist

Signed installers are built in GitHub Actions from a version tag. This checklist covers version bumps, signing secrets, publishing, and rollback.

## 1. Bump the version

```sh
npm run version:bump -- 0.2.0        # or: node scripts/bump-version.mjs 0.2.0
npm run version:bump -- 0.2.0 --dry-run
```

The script updates `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock` together and refuses invalid versions. Versions are semver without a leading `v`.

## 2. Signing keys and GitHub secrets

Add these under **Settings › Secrets and variables › Actions** in the repository.

| Secret | Purpose |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Updater signing key (required). Contents of the private key file, or the base64 string printed by `tauri signer generate` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Password for the updater key (empty if generated without one) |
| `APPLE_CERTIFICATE` | Base64 `.p12` Developer ID Application certificate (macOS signing) |
| `APPLE_CERTIFICATE_PASSWORD` | Password for the `.p12` |
| `APPLE_SIGNING_IDENTITY` | Common name of the signing identity, e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | Apple ID and app-specific password for notarization |
| `WINDOWS_CERTIFICATE` | Base64 code-signing `.pfx` (Windows signing) |
| `WINDOWS_CERTIFICATE_PASSWORD` | Password for the `.pfx` |

Generate an updater keypair and keep the private key out of the repository:

```sh
CI=true npx tauri signer generate -w ~/.tauri/ultron.key
```

Put the printed public key into `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`. The repository currently carries a development public key generated for this workspace; replace it with your own public key (and the matching `TAURI_SIGNING_PRIVATE_KEY` secret) before the first public release.

## 3. Build and publish

1. Commit the version bump and push the tag:

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

2. `.github/workflows/release.yml` runs on the tag (or manually via **Run workflow**):
   - Linux (`ubuntu-22.04`): `--bundles deb` → `.deb` + `.deb.sig`
   - Windows (`windows-latest`): `--bundles nsis` → NSIS `.exe` + `.sig`
   - macOS (`macos-latest`): `--bundles app,dmg` → `.dmg`, `.app.tar.gz` + `.sig`
   - Each job runs `npm test` and `cargo test` first, writes `release-config.json` with the updater endpoint `https://github.com/<owner>/<repo>/releases/latest/download/latest.json` and `createUpdaterArtifacts: true`, imports the Windows certificate when present, and uses `tauri-apps/tauri-action` to sign and upload artifacts plus `latest.json` to a **draft** GitHub Release.
3. Download the draft release artifacts and check:
   - Every installer and its `.sig` are attached; `latest.json` lists the right version, URLs and signatures.
   - Install the build on each platform and confirm **Help › Check for Updates…** (or the About dialog) reports the current version.
4. Publish the draft release. Only then does `/releases/latest/download/latest.json` become the live update channel.

To build signed updater artifacts locally (Linux example):

```sh
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/ultron.key)"
CI=true npm run tauri build -- --config release-config.json --bundles deb
```

`release-config.json` is not committed; create it with:

```json
{
  "plugins": {
    "updater": {
      "endpoints": ["https://github.com/OWNER/REPO/releases/latest/download/latest.json"]
    }
  },
  "bundle": { "createUpdaterArtifacts": true }
}
```

For a manual manifest (or a mirror), use the included generator:

```sh
npm run release:manifest -- --version 0.2.0 \
  --base-url https://github.com/OWNER/REPO/releases/download/v0.2.0 \
  --platform linux-x86_64=src-tauri/target/release/bundle/deb/Ultron_0.2.0_amd64.deb \
  --out latest.json
```

## 4. Verify the update path

1. Install the previous version (for example `0.1.0`).
2. Publish the draft release for the new version.
3. Open the app: the startup check (or **Help › Check for Updates…**) shows the update prompt with the new version.
4. Choose **Install update**, let it verify the signature and download, then **Restart now**.
5. Confirm the new version in **Help › About Ultron** and **Help › Check for Updates…**.

The Tauri updater verifies the minisign signature and signed version (`requireSignedVersion` is enabled) before installing. If the download fails, the manifest is malformed, the signature does not match the public key, or the version is not newer, installation is aborted and the working version keeps running.

## 5. Rollback

Never reuse a version number.

- **Before anyone updated (draft release or just published):** delete the release (or convert it back to a draft) and delete the tag. Restore the previous release's `latest.json` as the latest release asset if it was replaced, so update checks resolve to the last known-good version.
- **After users updated:** publish a fixed release with a **higher** version (for example `0.2.1`). Because signed versions must increase, a rollback manifest pointing at an older version is rejected by clients; a higher fixed version is the supported rollback path.
- **Post-rollback checks:** confirm `/releases/latest/download/latest.json` serves the intended manifest, install it over the bad build, and verify the app version and that user data in the app data folder is intact.

## 6. Release checklist (copy per release)

- [ ] Version bumped with `npm run version:bump -- X.Y.Z` and committed
- [ ] `npm test`, `npm run check`, `cargo test --manifest-path src-tauri/Cargo.toml` pass locally
- [ ] Tag `vX.Y.Z` pushed
- [ ] Release workflow green on Linux, Windows and macOS
- [ ] Draft release has all installers, `.sig` files and `latest.json`
- [ ] Installer smoke-tested on each platform
- [ ] Draft published; previous version updates to the new one
- [ ] `latest.json` from the previous release archived for rollback
