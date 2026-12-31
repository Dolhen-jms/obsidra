# The oldest system Obsidra supports. What is built here runs on anything newer.
FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    build-essential curl ca-certificates git pkg-config libgtk-4-dev libadwaita-1-dev \
    desktop-file-utils appstream rpm file && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rust CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
# A fixed installer that is checked before it runs, and the Rust of the flake and of ci.yml: change them together.
ARG RUSTUP=1.28.2 RUST=1.100.1
RUN set -eu; arch=$(uname -m); \
    case $arch in \
    x86_64) sum=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c ;; \
    aarch64) sum=e3853c5a252fca15252d07cb23a1bdd9377a8c6f3efa01531109281ae47f841c ;; \
    *) echo "no Rust installer is known for $arch" >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/rustup-init "https://static.rust-lang.org/rustup/archive/$RUSTUP/$arch-unknown-linux-gnu/rustup-init"; \
    echo "$sum  /tmp/rustup-init" | sha256sum -c; \
    chmod +x /tmp/rustup-init; \
    /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain "$RUST"; \
    rm /tmp/rustup-init; \
    chmod -R a+rwX /opt/rust /opt/cargo
WORKDIR /src
