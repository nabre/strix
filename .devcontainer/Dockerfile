FROM mcr.microsoft.com/devcontainers/base:ubuntu-24.04

# System libraries for the egui/winit front end and fonts: the same set CI installs
# (.github/workflows/ci.yml → packages), plus the tools the agents' hooks use.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
      libgtk-3-dev libfontconfig1-dev libfreetype-dev mesa-vulkan-drivers \
      jq ripgrep \
 && rm -rf /var/lib/apt/lists/*

# Rust as CI uses it (stable, minimal profile + rustfmt/clippy, wasm target), installed
# here instead of the devcontainers "rust" feature: that feature also asks for the
# SYS_PTRACE capability and an unconfined seccomp profile, which the rooms' isolation
# check (progetto-dev) refuses. The toolchain belongs to the room user so that
# `rustup target add` and `cargo install` work without sudo.
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:$PATH
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
      | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable \
          --component rustfmt,clippy --target wasm32-unknown-unknown \
 && chown -R vscode:vscode /usr/local/rustup /usr/local/cargo \
 && rustc --version && cargo --version

# Trunk, which serves the web build (`cargo xtask dev --web`, apps/strix-web/Trunk.toml), from
# its GitHub release: one fixed version, checked against the SHA-256 of that release's archive.
# The musl build is statically linked, so it runs whatever glibc the image has; the gnu build of
# 0.22.2 needs glibc 2.39 and on anything older the loader warns "version `GLIBC_2.39' not found".
# To move to another version change the three values together; the checksums are the `digest`
# of the two musl archives in https://api.github.com/repos/trunk-rs/trunk/releases/tags/v<version>.
ARG TRUNK_VERSION=0.22.2
ARG TRUNK_SHA256_X86_64=4a90216d93c553f3d8b7401fce0dee588e0fb1eb1c6a379ebac81fabe820f25b
ARG TRUNK_SHA256_AARCH64=3485963cc854763d098a9702b5c98834fa7bfed7240a457ef00a5612b403c9e1
RUN set -eu; \
    case "$(uname -m)" in \
      x86_64) arch=x86_64; sum="$TRUNK_SHA256_X86_64" ;; \
      aarch64|arm64) arch=aarch64; sum="$TRUNK_SHA256_AARCH64" ;; \
      *) echo "trunk: no release build for $(uname -m)" >&2; exit 1 ;; \
    esac; \
    curl --proto '=https' --tlsv1.2 -sSfL -o /tmp/trunk.tar.gz \
      "https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-${arch}-unknown-linux-musl.tar.gz"; \
    echo "${sum}  /tmp/trunk.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/trunk.tar.gz -C /usr/local/bin trunk; \
    rm /tmp/trunk.tar.gz; \
    test "$(trunk --version 2>&1)" = "trunk ${TRUNK_VERSION}"

# Mount points must exist with the right owner before the volumes are mounted,
# otherwise the volumes are created owned by root.
RUN mkdir -p /home/vscode/.claude /home/vscode/.codex /home/vscode/.gemini /opt/craft \
 && chown vscode:vscode /home/vscode/.claude /home/vscode/.codex /home/vscode/.gemini /opt/craft
