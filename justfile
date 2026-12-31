# Obsidra: `just` lists the commands. Run them inside `nix develop`.

set shell := ["bash", "-euo", "pipefail", "-c"]

# One build folder for the repository and all its worktrees (the flake sets it too).
export CARGO_TARGET_DIR := env_var_or_default("CARGO_TARGET_DIR", env_var("HOME") + "/.cache/cargo-target/obsidra")

# The tests compare English words, also on a computer that speaks something else.
export LC_ALL := "C.UTF-8"

default:
    @just --list --unsorted

# Lint, warnings are errors. The two styles that only the newest Rust asks for would touch the original's code for nothing.
lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings -A unknown-lints -A clippy::chunks_exact_to_as_chunks -A clippy::cloned_ref_to_slice_refs

# Tests: all of them, or `just test -p obsidra-core`
test *args="--workspace":
    cargo test --locked --no-fail-fast {{args}}

# What is installed, and the texts for the translators
check:
    packaging/check.sh
    python3 scripts/texts.py --check >/dev/null

# Known vulnerabilities, licences and sources of the dependencies
audit:
    cargo deny --locked check

# Everything CI checks
ci: lint test check audit

# Starts a debug build that touches none of the real settings, trash or index: `just try [folder]`
try folder="":
    #!/usr/bin/env bash
    set -euo pipefail
    at=${XDG_RUNTIME_DIR:-/tmp}/obsidra-try
    mkdir -p "$at"/{config,trash,home/Documents,home/Pictures}
    echo "settings, trash and home of this trial: $at"
    folder={{quote(folder)}}
    OBSIDRA_NEW_INSTANCE=1 OBSIDRA_CONFIG_DIR=$at/config OBSIDRA_TRASH_DIR=$at/trash OBSIDRA_INDEX_HOME=$at/home \
        cargo run -q --locked -p obsidra -- "${folder:-$at/home}"

# Writes a new version into every file that has one, on a branch of its own: `just release 0.3.1.2`
release version:
    #!/usr/bin/env bash
    set -euo pipefail
    v={{quote(version)}}
    [[ $v =~ ^[0-9]+\.[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || { echo "a version looks like 0.3.1.2" >&2; exit 1; }
    [[ $(git branch --show-current) != main ]] || git switch -c "chore/release-v$v"
    today=$(date +%F)
    # Cargo takes three numbers only: the fourth stands behind a plus there.
    cargo=$v; [[ $v != *.*.*.* ]] || cargo=${v%.*}+${v##*.}
    grep -q "^## $v (" CHANGELOG.md || { echo "CHANGELOG.md has no section '## $v (unreleased)' yet" >&2; exit 1; }
    sed -i "s/^## ${v//./\\.} (unreleased)/## $v ($today)/" CHANGELOG.md
    sed -i "0,/^version = \".*\"/s//version = \"$cargo\"/" Cargo.toml
    cargo update --workspace --offline
    sed -i "s/^pkgver=.*/pkgver=$v/; s/^pkgrel=.*/pkgrel=1/" packaging/PKGBUILD
    grep -q "<release version=\"$v\"" data/*.metainfo.xml ||
        sed -i "0,/^    <release /s//    <release version=\"$v\" date=\"$today\"\/>\n    <release /" data/*.metainfo.xml
    just check
    git diff --stat
    echo "next: commit 'chore: release v$v', pull request to main, and once it is merged: just tag $v"

# Tags main, which publishes the release: `just tag 0.3.1.2`, or `just tag 0.3.1.2-rc.1` to try it out
tag version:
    #!/usr/bin/env bash
    set -euo pipefail
    v={{quote(version)}}
    git fetch -q origin main
    has=$(git show origin/main:Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1 | tr + .)
    [[ ${v%-rc.*} == "$has" ]] || { echo "main has the version $has, not $v" >&2; exit 1; }
    git tag -a "v$v" -m "Obsidra $v" origin/main
    git push origin "v$v"

# Labels and milestones on GitHub
gh-setup:
    .claude/skills/git-github/github-setup.sh

# Removes the build folder
clean:
    cargo clean
