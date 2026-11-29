FROM mcr.microsoft.com/devcontainers/base:ubuntu-24.04

# System libraries for the egui/winit front end and fonts: the same set CI installs
# (.github/workflows/ci.yml → packages), plus the tools the agents' hooks use.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      pkg-config libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
      libgtk-3-dev libfontconfig1-dev libfreetype-dev mesa-vulkan-drivers \
      jq ripgrep \
 && rm -rf /var/lib/apt/lists/*

# Mount points must exist with the right owner before the volumes are mounted,
# otherwise the volumes are created owned by root.
RUN mkdir -p /home/vscode/.claude /home/vscode/.codex /home/vscode/.gemini /opt/craft \
 && chown vscode:vscode /home/vscode/.claude /home/vscode/.codex /home/vscode/.gemini /opt/craft
