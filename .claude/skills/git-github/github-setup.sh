#!/usr/bin/env bash
# Synchronise labels et milestones du dépôt courant. Idempotent, ne supprime rien.
# Communs : ici. Propres au projet : .claude/github.conf. Option : --dry-run.
set -euo pipefail

dry=0
[ "${1:-}" = "--dry-run" ] && dry=1
conf="$(git rev-parse --show-toplevel)/.claude/github.conf"
[ -f "$conf" ] || { echo "absent : $conf (modèle : modeles/github.conf du skill git-github)" >&2; exit 1; }
R=$(gh repo view --json nameWithOwner -q .nameWithOwner)
echo "dépôt     $R"

label() { # nom couleur description
  echo "label     $1"
  [ $dry = 1 ] || gh label create "$1" -R "$R" -c "$2" -d "$3" --force >/dev/null
}

label feat     1d76db "New feature"
label fix      d73a4a "Bug fix"
label docs     0e8a16 "Documentation"
label refactor c5def5 "Restructuring without behaviour change"
label chore    ededed "Tooling, dependencies, release"
label epic     3e4b9e "Large feature grouping sub-issues"
label spike    fbca04 "Time-boxed technical exploration"
label blocking b60205 "Blocks a milestone"

existing=$(gh api "repos/$R/milestones?state=all&per_page=100" -q '.[] | "\(.number)\t\(.title)"')
while IFS='|' read -r kind name desc; do
  case "$kind" in
    zone) label "$name" 5319e7 "$desc" ;;
    milestone)
      num=$(awk -F'\t' -v t="$name" '$2 == t { print $1 }' <<<"$existing")
      echo "milestone $name (${num:+mise à jour}${num:-création})" | sed -E 's/mise à jour[0-9]+/mise à jour/'
      [ $dry = 1 ] && continue
      if [ -n "$num" ]; then
        gh api -X PATCH "repos/$R/milestones/$num" -f description="$desc" >/dev/null
      else
        gh api "repos/$R/milestones" -f title="$name" -f description="$desc" >/dev/null
      fi ;;
    '' | '#'*) ;;
    *) echo "ligne inconnue dans $conf : $kind" >&2; exit 1 ;;
  esac
done <"$conf"
