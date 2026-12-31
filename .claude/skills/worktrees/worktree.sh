#!/usr/bin/env bash
# Un worktree par branche, dans .claude/worktrees/ du dossier principal. Voir SKILL.md.
set -euo pipefail

usage() { echo "worktree.sh nouveau <branche> [base] | liste | nettoyer [--essai]"; }
mourir() { echo "$*" >&2; exit 1; }

principal=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
[ -n "$principal" ] || mourir "pas dans un dépôt git"
dossier=$principal/.claude/worktrees

# Ignoré sans toucher au .gitignore du projet.
ignorer() {
  local f; f=$(git -C "$principal" rev-parse --path-format=absolute --git-common-dir)/info/exclude
  mkdir -p "$(dirname "$f")" "$dossier"
  grep -qxF '/.claude/worktrees/' "$f" 2>/dev/null || echo '/.claude/worktrees/' >>"$f"
}

# Chemin et branche de chaque worktree géré ici (séparés par une tabulation).
geres() {
  git -C "$principal" worktree list --porcelain | awk -v d="$dossier/" '
    /^worktree / { w = substr($0, 10) }
    /^branch /   { if (index(w, d) == 1) print w "\t" substr($0, 19) }'
}

occupe() { # un programme a-t-il ce dossier pour dossier courant ?
  local c
  for c in /proc/[0-9]*/cwd; do
    c=$(readlink "$c" 2>/dev/null) || continue
    case "$c/" in "$1"/*) return 0 ;; esac
  done
  return 1
}

# Raison de garder le worktree ; vide s'il peut partir.
raison() { # chemin branche
  local sommet pr reste
  sommet=$(git -C "$1" rev-parse HEAD)
  # Le commit doit être celui de la PR fusionnée : un squash ne se voit pas dans l'historique.
  pr=$(gh pr list --head "$2" --state merged --json headRefOid -q '.[].headRefOid' 2>/dev/null) ||
    { echo "GitHub injoignable"; return; }
  [ -n "$pr" ] || { echo "PR pas fusionnée"; return; }
  grep -qxF "$sommet" <<<"$pr" || { echo "!! commits absents de la PR fusionnée"; return; }
  [ -z "$(git -C "$1" status --porcelain)" ] || { echo "!! fichiers non commités"; return; }
  # git supprimerait les fichiers ignorés sans prévenir : seuls ceux qui se régénèrent peuvent partir.
  reste=$(git -C "$1" status --porcelain --ignored | sed -n 's/^!! //p' |
    grep -vE '(^|/)(target|node_modules|dist|build|gen|\.direnv|\.svelte-kit)/$|(^|/)result(-[^/]*)?$' || true)
  [ -z "$reste" ] || { echo "!! fichiers ignorés à sauver : $(tr '\n' ' ' <<<"$reste")"; return; }
  ! occupe "$1" || { echo "un programme y tourne"; return; }
}

nettoyer() { # essai
  local w b r liste
  liste=$(geres)
  [ -n "$liste" ] || return 0
  while IFS=$'\t' read -r w b; do
    r=$(cd "$principal" && raison "$w" "$b" </dev/null)
    if [ -n "$r" ]; then
      echo "gardé     $b : $r"
    elif [ "$1" = 1 ]; then
      echo "à supprimer  $b"
    else
      git -C "$principal" worktree remove "$w" && git -C "$principal" branch -q -D "$b"
      echo "supprimé  $b (PR fusionnée)"
    fi
  done <<<"$liste"
  git -C "$principal" worktree prune
}

nouveau() { # branche [base]
  local b=$1 base=${2:-main} w=$dossier/${1//\//-}
  git check-ref-format --branch "$b" >/dev/null || mourir "nom de branche invalide : $b"
  [ "$b" != main ] || mourir "jamais de travail direct sur main"
  ignorer
  nettoyer 0
  git -C "$principal" fetch -q origin
  if git -C "$principal" show-ref -q --verify "refs/heads/$b"; then
    git -C "$principal" worktree add -q "$w" "$b"
  elif git -C "$principal" show-ref -q --verify "refs/remotes/origin/$b"; then
    git -C "$principal" worktree add -q --track -b "$b" "$w" "origin/$b"
  else
    # La base distante d'abord : la copie locale peut être en retard.
    git -C "$principal" show-ref -q --verify "refs/remotes/origin/$base" && base=origin/$base
    git -C "$principal" worktree add -q --no-track -b "$b" "$w" "$base"
  fi
  echo "worktree  $w"
}

case "${1:-}" in
  nouveau) [ $# -ge 2 ] || { usage; exit 1; }; nouveau "$2" "${3:-main}" ;;
  liste) git -C "$principal" worktree list ;;
  nettoyer) if [ "${2:-}" = --essai ]; then nettoyer 1; else nettoyer 0; fi ;;
  *) usage; exit 1 ;;
esac
