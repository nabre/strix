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

# Mount points must exist with the right owner before the volumes are mounted,
# otherwise the volumes are created owned by root.
RUN mkdir -p /home/vscode/.claude /home/vscode/.codex /home/vscode/.gemini /opt/craft \
 && chown vscode:vscode /home/vscode/.claude /home/vscode/.codex /home/vscode/.gemini /opt/craft
