# Security policy

## Reporting a vulnerability

Please report security problems privately, through GitHub's private
vulnerability reporting: the repository's **Security** tab, **Report a
vulnerability** (<https://github.com/jm2/nodewright/security/advisories/new>).
If that isn't available, open an issue that asks for a private contact,
without details of the problem.

Include the Nodewright version and package (Flatpak, .deb, Windows
installer, …), what an attacker needs (a game you join, a player in a game
you host, a position on the network), and how to reproduce it.

## Supported versions

The latest release. Fixes ship as a new release.

## What a game on the network trusts

Nodewright's multiplayer is for a local network (Internet play is for
later: ADR 0007 in `docs/decisions`), and assumes the people on it aren't
out to attack each other's computers. Within that:

- **Hosting.** A host (the game, or `nodewright-server`) accepts anyone who
  can reach its port. It limits what one connection can cost it: 64
  connections, 16 of them still introducing themselves, 5 seconds to do so,
  a small first message and small commands, at most 1,000 messages a second
  and 16 commands a tick per player, and a bounded queue to each player,
  whose connection is closed if it falls that far behind. A player can still
  slow a match by playing badly, and anyone can join an open seat.
- **Joining.** The client checks what a host sends: the board's size, the
  players and owners it names, and the size of every update, so a hostile
  host can end the match but not crash the game or exhaust its memory.
- **Encryption, not identity.** Connections use QUIC (TLS 1.3), with a
  certificate the host makes for each session. A game found on the network
  is announced with its certificate's fingerprint, and the client accepts
  only that certificate; but the announcements (mDNS) aren't
  authenticated, so anyone on the network can announce a game, and
  `--find` joins the first it hears. Joining by address accepts the
  certificate the host presents and shows its fingerprint (the host shows
  it too, to compare), unless `--fp` names the one to expect. Reconnecting
  to a match accepts only the certificate first seen.
- **Taking a seat back.** A player who drops out gets their seat back with
  the token the host gave them. One who restarts the game gets it back by
  name, while the seat is away; so can someone else using that name. The
  host then issues a new token, so the player who lost the seat can't take
  it back silently.
- **Privacy.** The game's default player name is "Player", not your
  account's name, since other players see it.

## Packages

The `.deb`, `.rpm` and Arch packages use the system's libraries and get
their fixes from the distribution. The Flatpak gets them from its runtime
(Freedesktop 26.08) when you update it. The Windows, macOS and Android
packages carry everything they need in their programs, so a fix in one of
the Rust crates Nodewright builds ships as a new release.

Those crates are checked against the RustSec advisory database: CI on
every push and pull request, and the
[Rust advisories](.github/workflows/advisories.yml) workflow checks main's
and the latest release's `Cargo.lock` every day. cargo-deny
(`deny.toml`) allows crates from crates.io only, under the licences
`packaging/about.toml` lists.

## Verifying a download

From the release after 0.1.2, the Android package is signed with the
project's own key, and Android installs an update only if it has the same
one. 0.1.0, 0.1.1 and 0.1.2 are each signed with a one-off key, as the
project's didn't exist yet: uninstall any of them before installing a later
release. The other packages aren't signed: no Developer ID or notarisation
for macOS (the app is signed ad hoc, so macOS asks before its first launch),
no Authenticode signature for Windows (SmartScreen may warn), and no GPG
signature for the `.deb`, `.rpm` or Arch packages. What each release has for
all of them is a `SHA256SUMS.txt` over its exact assets and GitHub build
provenance for each asset, which ties it to the release workflow, the release tag and its
commit. Check a download against both with the
[GitHub CLI](https://cli.github.com/) (`gh`), setting `f` to the file you
downloaded and `vX.Y.Z` to its release. On Linux or macOS, in bash or zsh
(on macOS, `shasum -a 256` in place of `sha256sum`):

```sh
f=nodewright-macos-aarch64.dmg
sha256sum --check --ignore-missing SHA256SUMS.txt &&
commit="$(gh api repos/jm2/nodewright/commits/vX.Y.Z --jq .sha)" && [ -n "$commit" ] &&
gh attestation verify "$f" --repo jm2/nodewright \
    --signer-workflow jm2/nodewright/.github/workflows/release.yml \
    --source-ref refs/tags/vX.Y.Z --source-digest "$commit" \
    --deny-self-hosted-runners
```

On Windows, in PowerShell:

```powershell
$f = 'nodewright-windows-x86_64-setup.exe'
$line = '{0}  {1}' -f (Get-FileHash $f -Algorithm SHA256).Hash.ToLower(), $f
if ((Get-Content SHA256SUMS.txt) -notcontains $line) { throw "$f doesn't match SHA256SUMS.txt" }
$commit = gh api repos/jm2/nodewright/commits/vX.Y.Z --jq .sha
if ($commit) {
    gh attestation verify $f --repo jm2/nodewright `
        --signer-workflow jm2/nodewright/.github/workflows/release.yml `
        --source-ref refs/tags/vX.Y.Z --source-digest $commit `
        --deny-self-hosted-runners
    if ($LASTEXITCODE -ne 0) { throw "the provenance of $f doesn't verify" }
} else { throw "couldn't look up the commit of vX.Y.Z" }
```

Both stop if the tag's commit can't be looked up: `gh` doesn't check an
empty `--source-digest`.

A `SHA256SUMS.txt` downloaded from the same page only shows the download
wasn't damaged; the attestation, checked by `gh` against GitHub's signing
service, is what shows that Nodewright's release workflow built the file
from that tag.

None of the packages update themselves, and the Flatpak is a single-file
bundle, not a repository: `flatpak update` updates its runtime but never
Nodewright. Install each new release to update (watch the repository's
releases to hear of them).
