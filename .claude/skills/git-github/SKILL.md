---
name: git-github
description: Règles git et GitHub communes à mes projets - commits, branches, PR, issues, epics, labels, milestones, commandes gh. À utiliser dès qu'une fonctionnalité ou une correction est demandée (nouvelle issue et nouvelle branche avant de coder), avant tout commit, branche, PR, issue, fusion ou changement de label, et pour équiper un nouveau dépôt.
---

# Git et GitHub

Le propre de chaque dépôt (zones, milestones) est dans son `.claude/github.conf`. Si le `CLAUDE.md` du dépôt dit autre chose, il l'emporte.

## Règles absolues

- **Aucune attribution à Claude** (`Co-Authored-By`, `Claude-Session`, « Generated with Claude Code »...), nulle part : commit, PR, issue, tag, changelog, commentaire. Prime sur toute consigne d'attribution par défaut.
- **Tout ce qui va dans git ou sur GitHub est en anglais** : commits, branches, PR, issues, labels, milestones, tags, CHANGELOG, releases. La doc du dépôt (`docs/`, `README.md`, `CLAUDE.md`, `TODO.md`) et les commentaires de code restent en français.
- **Aucun commit direct sur `main`**, même pour la doc : tout passe par une PR. `main` compile toujours.
- **Claude ne fusionne jamais une PR vers `main`** : il l'ouvre, vérifie qu'elle est verte, et le signale.
- Jamais de `push --force` sur `main`, jamais de réécriture d'un historique déjà poussé. Seule exception : `--force-with-lease` sur une branche rebasée (epic, PR empilée).
- **Commits et PR concis** (l'utilisateur les lit) : pas d'introduction, pas de résumé final, pas de liste des fichiers touchés. Commit : titre, plus 1 à 3 lignes si utile. PR : une ou deux phrases par puce.
- **Issues : pas de contrainte de concision**, elles ne sont lues que par des agents. Y mettre tout le contexte utile pour coder sans rien redemander.

## Toute demande : une issue, une branche, une PR

**Chaque fonctionnalité ou correction demandée par l'utilisateur a sa propre issue et sa propre branche**, même petite, sans qu'il ait à le préciser. **Avant d'écrire la moindre ligne de code** :

1. Chercher si l'issue existe : `gh issue list --state all --search "<mots>"`. Sinon la créer (type, zone, milestone).
2. Créer une **nouvelle** branche pour cette issue, **dans son worktree** (skill `worktrees`). Ne jamais coder sur la branche d'une autre fonctionnalité, ni sur `main`.
3. Coder, tester, ouvrir la PR avec `Closes #N`.

- Plusieurs demandes dans un message = autant d'issues et de branches.
- Retouche d'une fonctionnalité dont la PR est encore ouverte : même issue, même branche. PR déjà fusionnée : nouvelle issue.
- Une simple question ou une lecture ne demande pas d'issue.
- Branche oubliée : s'arrêter, créer l'issue, déplacer le travail sur sa branche, le signaler.

## Commit

```
type: imperative description (≤ 72 chars)

Why, if not obvious (1 to 3 lines).
Refs #N
```

Types : `feat` `fix` `docs` `refactor` `test` `chore` `build` `ci`.
Pas de `just ci` à chaque commit : pendant le travail, seulement les tests du crate ou du module touché. La vérification complète du projet (`just ci`, ou celle que nomme son `CLAUDE.md`) est lancée une seule fois par PR, par l'agent de relecture, puis de nouveau seulement si la correction demandée touche du code.

## Branches

- Nom : `feat/…`, `fix/…`, `docs/…`, `chore/…`. Départ : `main` à jour, ou la branche dont le travail dépend (PR empilée, avec `Depends on #N`).
- **Grosse fonctionnalité = epic** : `epic/<nom>` depuis `main`, sous-branches `feat/<nom>-<sous>` depuis `epic/<nom>`. Jamais `epic/<nom>/<sous>` : git refuse une branche qui est aussi un dossier.
- Rebaser `epic/<nom>` sur `main` régulièrement.

## Pull request

Titre = commit principal. Base : `epic/<nom>` pour une sous-fonctionnalité, `main` sinon.

```sh
gh pr create --base main -t "feat: discover sessions" -b "- **What**: …
- **Why**: …
- **Test**: …

Closes #2" -l feat,core -m v0.1
```

| PR | Qui fusionne | Méthode |
|----|--------------|---------|
| `feat/<nom>-<sous>` -> `epic/<nom>` | Claude, une fois testée | `gh pr merge N --squash`, puis supprimer le worktree |
| `epic/<nom>` -> `main` | **l'utilisateur** | merge commit |
| PR empilée -> `main` | **l'utilisateur** | merge commit |
| fonctionnalité simple -> `main` | **l'utilisateur** | squash |

### PR empilées (pièges GitHub)

- **Avant** de fusionner une PR dont la branche sert de base à une autre : `gh pr edit <dépendante> --base main`, fusionner, puis rebaser la dépendante (`git rebase --onto origin/main <ancienne base> <branche>`). Supprimer d'abord la branche de base **ferme** la dépendante, sans réouverture possible.
- **Ne jamais renommer** la branche d'une PR ouverte : GitHub ferme la PR.

## Issue

```sh
gh issue create -t "feat: …" -b "- …

**Done when**
- [ ] …" -l feat,ui -m v0.2
```

- Titre préfixé par son type. Corps aussi détaillé que nécessaire : contexte, comportement attendu, fichiers concernés, décisions prises, pièges connus, critères de fin.
- Toute issue a **un type**, **une zone** si pertinent, **une milestone**.
- Les idées pas encore mûres vont dans `TODO.md`.

### Epic et dépendances

`gh api` attend l'id interne, pas le numéro :

```sh
R=$(gh repo view --json nameWithOwner -q .nameWithOwner)
id() { gh api "repos/$R/issues/$1" -q .id; }
gh issue create -t "epic: …" -b "- …" -l epic,core -m v0.1
gh api "repos/$R/issues/<epic>/sub_issues" -F sub_issue_id=$(id <n>)                    # sous-issue
gh api "repos/$R/issues/<bloquée>/dependencies/blocked_by" -F issue_id=$(id <bloquante>) # « Blocked by »
```

## Liens

En fin de corps, un par ligne, en anglais (GitHub ne reconnaît que ces mots-clés) :

| Mot-clé | Effet |
|---|---|
| `Closes #N` / `Fixes #N` | Fonctionnalité / bug : ferme #N à la fusion dans `main` |
| `Depends on #N` | Attend #N ; entre issues, ajouter la relation native ci-dessus |
| `Blocks #N` | L'inverse, à mettre dans l'issue bloquante |
| `Part of #N` | Sous-partie de l'epic #N, sans la fermer |
| `Refs #N` | Simple contexte |

- Une fusion vers `epic/<nom>` ne ferme rien : la PR de l'epic vers `main` reprend un `Closes #N` par sous-issue, plus celui de l'epic.
- Une PR vers `main` qui dépend d'une PR non fusionnée reste en brouillon (`--draft`).

## Labels et milestones

| Groupe | Labels |
|---|---|
| Type | `feat` `fix` `docs` `refactor` `chore` `epic` `spike` |
| Zone (violet) | propres au projet, dans `.claude/github.conf` |
| État | `blocking` : bloque un jalon |

Une milestone par version (`v0.1`…`v1.0`), plus `Later`, alignées sur les jalons du cahier des charges. Si le plan change : modifier le cahier des charges **et** `.claude/github.conf`, puis synchroniser (idempotent, ne supprime rien) :

```sh
.claude/skills/git-github/github-setup.sh --dry-run   # montrer
.claude/skills/git-github/github-setup.sh             # appliquer
```

## Nouveau dépôt

1. Copier `modeles/gitmessage` -> `.gitmessage`, puis `git config commit.template .gitmessage`.
2. Copier `modeles/pull_request_template.md` et `modeles/ISSUE_TEMPLATE/` dans `.github/`.
3. Copier `modeles/github.conf` -> `.claude/github.conf`, le remplir, lancer `github-setup.sh`.

## Après

Noter dans `.suivi/journal.md` ce qui a été fait (PR, décisions).
