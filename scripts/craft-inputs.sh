# shellcheck shell=bash
# Build inputs CI provides (storytold/craft-common-actions → gate-setup), made
# available in rooms the same way. Sourced by scripts/verifica.sh and scripts/prepara.sh.
#
# craft-i18n: the Language data at the commit pinned in craft-i18n.rev. Checked out
# once per commit into a cache shared by every room (/opt/craft, a Docker volume);
# each room points .stanze/craft-i18n at the commit its own branch pins, and the
# container sets CRAFT_I18N_DIR to that link (devcontainer.json → containerEnv).

CRAFT_CACHE="${CRAFT_CACHE:-/opt/craft}"

craft_i18n() {
  [[ -f craft-i18n.rev ]] || return 0
  local rev dir
  rev="$(tr -d '[:space:]' < craft-i18n.rev)"
  if ! [[ "$rev" =~ ^[0-9a-f]{40}$ ]]; then
    echo "craft-i18n.rev: expected one 40-character craft-i18n commit SHA, found '$rev'" >&2
    return 1
  fi
  dir="$CRAFT_CACHE/craft-i18n/$rev"
  if [[ ! -d "$dir/.git" ]]; then
    echo "==> craft-i18n ${rev:0:12}: first checkout into $dir"
    mkdir -p "$dir"
    if ! { git -C "$dir" init --quiet \
           && git -C "$dir" fetch --quiet --depth 1 https://github.com/storytold/craft-i18n.git "$rev" \
           && git -C "$dir" checkout --quiet FETCH_HEAD; }; then
      rm -rf "$dir"
      echo "craft-i18n: checkout of $rev failed" >&2
      return 1
    fi
  fi
  mkdir -p .stanze
  ln -sfn "$dir" .stanze/craft-i18n
  export CRAFT_I18N_DIR="$PWD/.stanze/craft-i18n" CRAFT_I18N_REQUIRED=1
}
