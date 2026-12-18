#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Write the flatpak-builder sources that vendor every crate in Cargo.lock, so
the Flatpak builds offline: each .crate from crates.io with the checksum the
lock file records, and the cargo configuration that uses them.

Usage: packaging/flatpak/cargo-sources.py Cargo.lock > packaging/flatpak/cargo-sources.json
(release.yml does this before each build; the JSON isn't kept in git.)
"""
import json
import sys
import tomllib

CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"

with open(sys.argv[1] if len(sys.argv) > 1 else "Cargo.lock", "rb") as f:
    lock = tomllib.load(f)
sources = []
for pkg in lock["package"]:
    source = pkg.get("source")
    if source is None:
        continue  # a workspace crate
    if source != CRATES_IO:
        sys.exit(f"{pkg['name']} comes from {source}; only crates.io is vendored")
    name, version, sha256 = pkg["name"], pkg["version"], pkg["checksum"]
    dest = f"cargo/vendor/{name}-{version}"
    sources.append({
        "type": "archive",
        "archive-type": "tar-gzip",
        "url": f"https://static.crates.io/crates/{name}/{name}-{version}.crate",
        "sha256": sha256,
        "dest": dest,
    })
    # cargo checks a vendored crate against this; "files" left empty skips
    # the per-file sums (the archive's own sha256 is checked above).
    sources.append({
        "type": "inline",
        "contents": json.dumps({"package": sha256, "files": {}}),
        "dest": dest,
        "dest-filename": ".cargo-checksum.json",
    })
sources.append({
    "type": "inline",
    "contents": '[source.vendored-sources]\ndirectory = "cargo/vendor"\n\n'
                '[source.crates-io]\nreplace-with = "vendored-sources"\n',
    "dest": "cargo",
    "dest-filename": "config.toml",
})
json.dump(sources, sys.stdout, indent=1)
print()
