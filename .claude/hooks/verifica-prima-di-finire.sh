#!/usr/bin/env bash
# Stop: dentro una stanza l'agente non può dichiarare finito il lavoro
# finché scripts/verifica.sh non è verde. Uscita 2 = l'agente deve continuare.
# Fuori dalle stanze (es. il regista sul tuo checkout) non fa nulla.
set -uo pipefail

ingresso="$(cat)"

[[ -z "${STANZA_NOME:-}" ]] && exit 0
# Evita il ciclo infinito: se l'agente è già ripartito per colpa di questo hook
# e torna a fermarsi, lo lasciamo andare (il fallimento resterà visibile in PR/CI).
[[ "$(jq -r '.stop_hook_active // false' <<<"$ingresso")" == "true" ]] && exit 0

cd "${CLAUDE_PROJECT_DIR:-.}"
if uscita="$(scripts/verifica.sh 2>&1)"; then
  exit 0
fi

{
  echo "scripts/verifica.sh è rosso: il lavoro non è finito. Ultime righe:"
  tail -n 60 <<<"$uscita"
  echo
  echo "Correggi, rilancia scripts/verifica.sh, poi completa commit, push e PR."
} >&2
exit 2
