#!/usr/bin/env bash
# PreToolUse: blocca i comandi che le regole a prefisso di settings.json
# non riescono a fermare (es. `git -C . push --force`, comandi concatenati).
# Uscita 2 = comando bloccato, il messaggio su stderr torna all'agente.
set -uo pipefail

cmd="$(jq -r '.tool_input.command // ""')"

blocca() {
  echo "Bloccato dalla guardia della stanza: $1" >&2
  echo "Se è davvero necessario, scrivilo nella consegna (PR o nota) alla voce 'Fuori ambito'." >&2
  exit 2
}

shopt -s nocasematch
# [^;&|]* resta dentro un solo comando: «git push x; rm -rf build» non è un push forzato.
S='[^;&|]*'
[[ $cmd =~ git${S}push${S}(--force|--mirror|[[:space:]]-[a-z]*f[a-z]*([[:space:]]|$)|[[:space:]]\+[^[:space:]]) ]] && blocca "push forzato"
[[ $cmd =~ git${S}push${S}([[:space:]:]|refs/heads/)(main|master)([[:space:]]|$) ]] && blocca "push su main/master"
[[ $cmd =~ --no-verify ]]                                    && blocca "--no-verify salta i controlli"
[[ $cmd =~ core\.hookspath ]]                                && blocca "cambiare core.hooksPath salta i controlli"
[[ $cmd =~ gh[[:space:]]+pr[[:space:]]+merge ]]               && blocca "il merge lo fa una persona"
# Le regole di GitHub le cambi tu (stanza github): gli agenti usano il tuo token.
SCRIVE='(-X|--method)[[:space:]=]*(POST|PUT|PATCH|DELETE)|[[:space:]](-f|-F|--field|--raw-field|--input)[[:space:]]'
[[ $cmd =~ gh[[:space:]]+api.*(rulesets|protection|/rules|vulnerability-alerts|security-fixes|actions/permissions|/merge|/collaborators|/keys|/hooks) ]] \
  && [[ $cmd =~ $SCRIVE ]] \
  && blocca "le regole e la sicurezza del repository le cambia una persona (stanza github)"
# Il repository stesso (cancellarlo, renderlo pubblico, rinominarlo): gh api repos/<o>/<r> in scrittura.
[[ $cmd =~ gh[[:space:]]+api[[:space:]]+(.*[[:space:]])?/?repos/[^/[:space:]]+/[^/[:space:]]+/?([[:space:]]|$) ]] \
  && [[ $cmd =~ $SCRIVE ]] \
  && blocca "le impostazioni del repository le cambia una persona"
[[ $cmd =~ gh[[:space:]]+api.*graphql.*mutation ]]           && blocca "le modifiche via GraphQL le fa una persona"
[[ $cmd =~ gh[[:space:]]+(repo[[:space:]]+(edit|delete|rename|archive)|ruleset[[:space:]]+(create|delete|edit)) ]] && blocca "le impostazioni del repository le cambia una persona"
[[ $cmd =~ STANZA_PUSH_PRINCIPALE ]]                         && blocca "il push diretto sul ramo principale lo fa una persona"
[[ $cmd =~ git[[:space:]].*worktree ]]                        && blocca "le stanze si gestiscono con il comando 'stanza' dall'esterno"
[[ $cmd =~ git[[:space:]]+(checkout|switch)[[:space:]]+(main|master)([[:space:]]|$) ]] && blocca "resta sul ramo della tua stanza"
# Repository solo git: il revisore scrive le note di revisione, lo sviluppatore no.
[[ "${STANZA_RUOLO:-}" != revisore && $cmd =~ git${S}notes${S}stanze-revisioni ]] && blocca "le note di revisione le scrive il revisore"
# rm ricorsivo su /, /*, ~ o la home, anche con le opzioni separate (rm -r -f /) o tra virgolette.
[[ $cmd =~ (^|[;&|[:space:]])rm[[:space:]]+((-[a-z-]+|--)[[:space:]]+)*[\"\']?(/|/\*|~|~/|~/\*|\$HOME|\$\{HOME\}|\$HOME/\*)[\"\']?([[:space:]]|$) ]] \
  && [[ $cmd =~ rm[[:space:]]+${S}(-[a-z]*r|--recursive) ]] && blocca "cancellazione di / o della home"

exit 0
