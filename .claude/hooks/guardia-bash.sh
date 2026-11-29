#!/usr/bin/env bash
# PreToolUse: blocca i comandi che le regole a prefisso di settings.json
# non riescono a fermare (es. `git -C . push --force`, comandi concatenati).
# Uscita 2 = comando bloccato, il messaggio su stderr torna all'agente.
set -uo pipefail

cmd="$(jq -r '.tool_input.command // ""')"

blocca() {
  echo "Bloccato dalla guardia della stanza: $1" >&2
  echo "Se è davvero necessario, scrivilo nella PR alla voce 'Fuori ambito'." >&2
  exit 2
}

shopt -s nocasematch
[[ $cmd =~ git.*push.*(--force|[[:space:]]-[a-z]*f[a-z]*([[:space:]]|$)|[[:space:]]\+[^[:space:]]) ]] && blocca "push forzato"
[[ $cmd =~ git.*push.*[[:space:]:](main|master)([[:space:]]|$) ]] && blocca "push su main/master"
[[ $cmd =~ --no-verify ]]                                    && blocca "--no-verify salta i controlli"
[[ $cmd =~ gh[[:space:]]+pr[[:space:]]+merge ]]               && blocca "il merge lo fa una persona"
[[ $cmd =~ git[[:space:]].*worktree ]]                        && blocca "le stanze si gestiscono con il comando 'stanza' dall'esterno"
[[ $cmd =~ git[[:space:]]+(checkout|switch)[[:space:]]+(main|master)([[:space:]]|$) ]] && blocca "resta sul ramo della tua stanza"
[[ $cmd =~ rm[[:space:]]+-[a-z]*r[a-z]*f?[a-z]*[[:space:]]+(/|~|\$HOME)([[:space:]]|/?$) ]] && blocca "cancellazione di / o della home"

exit 0
