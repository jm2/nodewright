# Packages and releases

`.github/workflows/release.yml` builds every package, each with a script in
the repository that also runs outside the workflow:

| Platform | Release asset | Built by | Notes |
|---|---|---|---|
| Linux x86_64, aarch64 | `nodewright-linux-x86_64.flatpak`, `nodewright-linux-aarch64.flatpak` | `packaging/flatpak/io.github.jm2.Nodewright.yml` (flatpak-builder) | Freedesktop 26.08 runtime. Allowed: the network (LAN games), Wayland with X11 as a fallback, the GPU, input devices (gamepads), sound. A single-file bundle, not a repository: install each release's to update |
| Debian 13 amd64, arm64 | `nodewright-amd64.deb`, `nodewright-arm64.deb` | `scripts/package-linux.sh deb` (cargo-deb, `[package.metadata.deb]` in `crates/client/Cargo.toml`) | Built on Debian 13. Its library dependencies come from the binaries (`$auto`), so apt refuses it where they're too old |
| Fedora x86_64, aarch64 | `nodewright-x86_64.rpm`, `nodewright-aarch64.rpm` | `scripts/package-linux.sh rpm` (cargo-generate-rpm, `[package.metadata.generate-rpm]`) | Built on Fedora 45, with its library requirements found by rpm's own tools |
| Arch Linux x86_64 | `nodewright-x86_64.pkg.tar.zst` | `scripts/package-arch.sh` (`packaging/arch/PKGBUILD`) | Built offline from the source and vendored-crate tarballs of `scripts/dist.sh` |
| macOS 11+, Apple silicon | `nodewright-macos-aarch64.dmg` | `scripts/bundle-macos.sh --arch aarch64 --dmg` | Signed ad hoc only ([below](#what-isnt-signed)) |
| Windows 10/11 x64, arm64 | `nodewright-windows-x86_64.zip`, `nodewright-windows-aarch64.zip` and their `-setup.exe` | `scripts/package-windows.sh --installer`, in MSYS2's CLANG64 or CLANGARM64 shell; `packaging/windows/nodewright.iss` (Inno Setup 6) | Unsigned. The installer installs for the current user unless they choose all users |
| Android 8+ (API 26), arm64 and x86_64 | `nodewright-android.apk` | `scripts/build-android.sh --unsigned`, then the workflow signs it | One package for phones and emulators, signed with the project's key ([below](#android-signing)), except 0.1.0, 0.1.1 and 0.1.2; not on Google Play |

Every package carries README.md, LICENSE and THIRD-PARTY-LICENSES.txt (the
licence of every crate built in, and the interface font's OFL). The
workflow makes that file once, with a pinned cargo-about, and every package
copies it: `scripts/notices.sh` copies the file `NODEWRIGHT_NOTICES` names
when it is set, and runs cargo-about otherwise.

The Linux jobs install the package they built with the distribution's own
package manager, which must find every dependency it declares, then run
`scripts/check-linux-install.sh`: the files are where they belong, the
desktop entry and the AppStream data validate, and both programs start.
`scripts/install-build-deps.sh deb|rpm|arch` installs what each build needs.

## The release workflow

Run with no tag, the workflow packages the selected branch as a dry run:
nothing is attested or published, and the APK is signed with a throwaway
key. Run on a release tag (as the workflow's ref and as its `tag` input),
it:

1. checks that the tag is annotated, points at the run's commit, and that
   the commit is on `main`, and that every version declaration agrees with
   the tag (`scripts/release-check.sh`, below);
2. builds every package from that commit;
3. writes `SHA256SUMS.txt` over the exact asset list (`RELEASE_ASSETS`: a
   missing or extra file stops the release);
4. attests build provenance for each asset and verifies each attestation
   as a user would, naming the tag and its commit;
5. creates a **draft** release holding exactly those assets and the tag's
   CHANGELOG section. Nothing is public until the draft is published by
   hand.

Run again on the same tag, it replaces the draft's assets; it refuses a
published release, and a draft holding any other file.

Only the last job can write to the repository (`contents: write`); every
other job reads. Every action is pinned to a full commit SHA and every
container to a digest, and Dependabot (`.github/dependabot.yml`) proposes
updates after they have been out for a week. The build jobs check out with
`persist-credentials: false`, and release builds use no caches, so nothing
an earlier run left can reach a release.

### Cutting a release

1. Open a pull request "release: prepare vX.Y.Z" that sets the version
   everywhere: `[workspace.package]` in `Cargo.toml` (then `cargo update -w`
   for `Cargo.lock`), `pkgver` in `packaging/arch/PKGBUILD`, a `<release>`
   with its date at the top of
   `packaging/linux/io.github.jm2.Nodewright.metainfo.xml`, and a
   `## [X.Y.Z] - date` section in `CHANGELOG.md` (the release notes).
   `scripts/release-check.sh vX.Y.Z` must pass. Merge it.
2. Tag the merge commit on `main` with an annotated tag, and push it:
   `git tag -a vX.Y.Z -m "Nodewright vX.Y.Z" && git push origin vX.Y.Z`.
3. Run the workflow on the tag:
   `gh workflow run release.yml --ref vX.Y.Z -f tag=vX.Y.Z`. (Run from a
   branch with a tag, it stops: the provenance would name the branch.)
   Until the project's Android key is set up, add `-f android_key=throwaway`
   ([below](#android-signing)).
4. Check the draft release (assets, notes), then publish it.

A prerelease (`v0.2.0-rc.1`) works the same way; the version in every file
is then `0.2.0-rc.1`, and the Windows installer's version resource
`0.2.0.0`.

### Android signing

Android installs an update only if it is signed with the installed app's
key, so every release needs the same one: losing it means every player has
to uninstall Nodewright, and lose their settings, to get the next release.
Make it once, and keep it and its password somewhere safe outside GitHub
too:

```sh
keytool -genkeypair -keystore nodewright-android.p12 -storetype PKCS12 -alias nodewright \
    -keyalg RSA -keysize 4096 -validity 36500 -dname "CN=Nodewright"   # asks for a password
base64 -w0 nodewright-android.p12 |
    gh secret set ANDROID_KEYSTORE --env android-release --repo jm2/nodewright
gh secret set ANDROID_KEYSTORE_PASSWORD --env android-release --repo jm2/nodewright  # asks for it
keytool -exportcert -keystore nodewright-android.p12 -alias nodewright | sha256sum | cut -d' ' -f1 |
    gh variable set ANDROID_CERTIFICATE_SHA256 --repo jm2/nodewright
```

The secrets belong to the `android-release` environment, which only `v*`
tags may deploy to (Settings → Environments → New environment; under
"Deployment branches and tags", "Selected branches and tags", add a tag
rule `v*`). Repository secrets would be readable by a workflow run from any
branch: `gh secret list --repo jm2/nodewright` should show no Android ones.

The `android` job builds an unsigned package. `android-sign`, which checks
out and runs nothing of the project's, signs it with this key, and stops
the release unless the certificate is the one `ANDROID_CERTIFICATE_SHA256`
names. Without the secrets and the variable a release stops there. A dry
run never asks for the environment, so never gets the key.

**Releasing without the key.** Run with `-f android_key=throwaway`, the
release signs the APK with a one-off key, as a dry run does, and the run
shows a warning. Nothing can update an install of that package, not even a
release signed the same way, so players must uninstall it, losing their
settings, before installing the next one; say so in the release notes. 0.1.0,
0.1.1 and 0.1.2 were released this way, before the project's key existed.

To sign a local build with the same key, `scripts/build-android.sh` reads
`NODEWRIGHT_KEYSTORE` (the file), `NODEWRIGHT_KEYSTORE_PASS` and, if they
differ from the keystore's only key and its password, `NODEWRIGHT_KEY_ALIAS`
and `NODEWRIGHT_KEY_PASS`. The passwords go to the signing tools through
the environment, never on a command line, where other users of the machine
could see them.

The version code Android compares is made from the version (0.1.4 is 104),
so a prerelease has the same one as its release, and minor and patch
numbers stop at 99.

### What isn't signed

The APK is the only package with a signature of the project's. The macOS
app is signed ad hoc (no Developer ID or notarisation, so macOS asks before
its first launch, and Gatekeeper may need right-click → Open), the Windows
programs have no Authenticode signature (SmartScreen may warn), and the
`.deb`, `.rpm` and Arch packages have no GPG signature. Each release has
`SHA256SUMS.txt` and build provenance for every asset instead:
[SECURITY.md](../SECURITY.md#verifying-a-download) shows how to check them.

## Other scripts

- `scripts/dist.sh`: the source tarball of HEAD and a tarball of the
  vendored crates (for building offline, as the Arch package does), and the
  licence notices.
- `scripts/package.sh`: quick local archives, a Linux `.tar.gz` and a
  Windows `.zip` cross-built with MinGW-w64 ([building.md](building.md)).
- `packaging/flatpak/cargo-sources.py Cargo.lock > packaging/flatpak/cargo-sources.json`:
  the crate list flatpak-builder downloads, as the Flatpak builds offline.
  The workflow makes it from the commit it builds; it isn't committed.
- `.github/workflows/advisories.yml` checks main's and the latest release's
  `Cargo.lock` against the RustSec advisory database every day.
- `.github/workflows/container-pins.yml` checks the digest-pinned build
  containers every day (`scripts/container-pins.py --check`; `--update`
  re-pins) and keeps an issue open while a tag has moved.

**Tested so far**, in containers: the `.deb` (built and installed on Ubuntu
24.04) and the `.rpm` (built on Ubuntu 24.04, its contents and
requirements checked); the APK, unsigned and signed. The Flatpak, Arch,
macOS and Windows jobs, and the workflow as a whole, haven't run yet: the
first dry run is their test.
