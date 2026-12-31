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

# Labels and milestones on GitHub
gh-setup:
    .claude/skills/git-github/github-setup.sh

# Removes the build folder
clean:
    cargo clean
