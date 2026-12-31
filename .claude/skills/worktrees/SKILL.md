---
name: worktrees
description: Un worktree git par branche, pour que plusieurs agents travaillent en même temps sur un projet sans se gêner. À utiliser avant de coder une fonctionnalité ou une correction, en reprenant une branche existante, et après la fusion d'une PR pour supprimer le worktree.
---

# Worktrees

**Une branche = un worktree = un agent.** Le dossier principal du projet reste à l'utilisateur : ne pas y coder, ne pas y changer de branche.

```sh
w=.claude/skills/worktrees/worktree.sh
$w nouveau feat/<nom>             # depuis origin/main
$w nouveau feat/<nom> epic/<epic> # depuis une branche parente
$w liste
$w nettoyer                       # supprime ceux dont la PR est fusionnée
$w nettoyer --essai               # montre sans rien faire
```

Les worktrees sont dans `.claude/worktrees/` du dossier principal (ignoré par git).

## Début

1. L'issue d'abord (skill `git-github`), puis `nouveau` : il nettoie les worktrees finis et affiche le chemin.
2. Entrer dedans : outil `EnterWorktree` avec `path`, ou `cd`. Tout s'y passe ensuite : code, tests, commits.
3. Si git répond que la branche est déjà ouverte ailleurs, un autre agent s'en occupe : le signaler, ne pas forcer.

## Pendant

- Ne modifier **que son worktree**. Celui d'un autre agent se lit, ne se touche pas.
- **Jamais `git stash`** : la pile est commune à tous les worktrees. Faire un commit `wip` local à la place.
- `.suivi/journal.md` et `.env` ne sont pas dans le worktree (ignorés par git) : utiliser ceux du dossier principal.
- `target/` et `node_modules/` sont propres à chaque worktree : première compilation longue, plusieurs Go.
- Un seul `just app-dev` à la fois : le port 5173 est commun.
- `nix` ne voit que les fichiers suivis : `git add` avant `nix build`.
- `just release` et `just tag` passent par `main` : les lancer du dossier principal, quand personne n'y travaille.

## Fin

La PR est fusionnée, dans `main` **ou dans sa branche parente** (epic, pile) : le worktree et la branche locale sont supprimés.

- PR fusionnée par Claude : `gh pr merge N --squash` **sans** `--delete-branch` (échoue dans un worktree), sortir (`ExitWorktree` avec `keep`, ou `cd`), puis `nettoyer`.
- PR fusionnée par l'utilisateur : `nettoyer` en début de session ; `nouveau` le fait aussi.

`nettoyer` garde et signale le worktree si : la PR n'est pas fusionnée, des fichiers ne sont pas commités, des commits sont postérieurs à la fusion, des fichiers ignorés seraient perdus, ou un programme y tourne. **Ne pas contourner avec `--force`** : voir avec l'utilisateur.

La branche sur GitHub reste : une autre PR peut en dépendre, et la supprimer la fermerait.
