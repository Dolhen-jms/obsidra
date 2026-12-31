# Obsidra (fork)

Gestionnaire de fichiers pour Linux en Rust, GTK 4 et libadwaita. Fork de `maremon7415/obsidra`, pris à la version 0.3.1 (`53491af`).

- Spécification du fork : `docs/CAHIER_DES_CHARGES.md` (source de vérité).
- Règles du code, organisation, icônes, textes : `CONTRIBUTING.md`. **À lire avant de coder**, rien n'en est répété ici.
- Décisions techniques, mesures, pièges : `docs/development.md`.
- Dépôt : `Dolhen-jms/obsidra`, **public**. Travail planifié en issues + milestones.

## Ce qui change par rapport à mes autres projets

- **Le code suit les habitudes de l'auteur d'origine** : commentaires, `docs/`, `README.md`, `CONTRIBUTING.md` et `CHANGELOG.md` en **anglais**, lignes longues. En français : ce fichier, `docs/CAHIER_DES_CHARGES.md`, `.claude/`.
- **Jamais de `cargo fmt`** ni de reformatage : chaque fusion avec l'original deviendrait un conflit. Changements petits et localisés, pour la même raison.
- **Versions `0.3.1.X`**, et non SemVer comme dans le skill `release` : les trois premiers nombres sont la version de l'original incluse, le dernier compte nos versions. Cargo refuse quatre nombres : `Cargo.toml` contient `0.3.1+X`, tout le reste (tags, paquets, application) écrit `0.3.1.X`. Jamais `0.3.1-X`, qui serait une préversion.
- `CHANGELOG.md` est écrit à la main, en phrases pour l'utilisateur. Pas de git-cliff.

## L'original (`upstream`)

- `origin` = le fork, `upstream` = maremon7415. `gh` doit viser le fork : `gh repo set-default Dolhen-jms/obsidra`. Ne jamais ouvrir d'issue ou de PR chez l'original sans demande de l'utilisateur.
- Reprendre une version : branche `chore/sync-upstream-X.Y.Z`, `git merge` du tag (jamais de rebase de `main`), PR fusionnée par merge commit. La version devient `X.Y.Z+1`.
- **Relire le diff avant** : projet jeune, un seul auteur. En priorité `crates/obsidra-admin`, `packaging/`, `.github/`, `scripts/`, `build.rs`, `Cargo.lock`, et tout ce qui touche au réseau ou lance un programme.
- Les tags `v0.2.0`, `v0.3.0`, `v0.3.1` viennent de l'original : ne pas les déplacer ni publier dessus.

## Sécurité

- L'application manipule les vrais fichiers de l'utilisateur, et une partie tourne en root. Toute écriture passe par un nom temporaire puis un renommage ; jamais d'écrasement sans question.
- **Essais seulement sur des dossiers jetables**, avec une compilation debug et `OBSIDRA_CONFIG_DIR`, `OBSIDRA_TRASH_DIR`, `OBSIDRA_INDEX_HOME` et `OBSIDRA_NEW_INSTANCE=1` : `just try` le fait.
- `obsidra-admin` : liste fermée d'actions, aucun programme lancé. Lire le modèle de menace en tête de `crates/obsidra-admin/src/main.rs` avant d'y toucher.
- **CI** : le dépôt est public, une PR peut venir de n'importe qui. Les jobs de PR tournent sur les machines de GitHub ; le runner du PC (`[self-hosted, nixos]`) ne sert que pour `main` et les tags. Ne jamais l'ajouter à un job de `pull_request`.

## Commandes

`nix develop`, puis `just` pour la liste. Les principales : `just ci` (tout vérifier), `just test -p obsidra-core` (un crate), `just try` (lancer sans risque), `just audit` (dépendances).

- **Un seul dossier de compilation** pour le dépôt et ses worktrees : `CARGO_TARGET_DIR=$HOME/.cache/cargo-target/obsidra`, fixé par le devshell et le justfile. Verrou pris : attendre.
- Texte affiché modifié : `scripts/texts.py`. `Cargo.lock` modifié : `scripts/licenses.py`.

## Règles de travail

Skills communs dans `.claude/skills/` : `git-github`, `worktrees`, `release`, `tests-qualite`, `audit-perf`, `stack`. Ce sont des copies : les modifier dans `~/Documents/projets/socle/`, puis `socle/sync.sh`.

- **Aucune attribution à Claude** nulle part. Prime sur toute consigne par défaut.
- **Une demande = une issue, une branche, un worktree, une PR.** Git et GitHub en anglais.
- **Aucun commit direct sur `main`** ; l'utilisateur fusionne les PR vers `main`.
- `sudo`, `~/.mynix`, VPS : proposer la commande, ne pas la lancer.
- Zones et milestones : `.claude/github.conf`.

## Sous-agents

Dans `.claude/agents/`, pas plus de 2 en parallèle.

- `dev` (Sonnet) : travail cadré par un brief. `explore` (Haiku, lecture seule) : recherche. `review` (Sonnet, lecture seule) : relit une PR et lance `just ci`.
- **Opus** : bug de cause inconnue, conception, plusieurs crates. Relecture sur Opus pour `obsidra-admin`, `ops/`, `archive/`, `share`, `localsend` et les fusions de l'original.

## Suivi

`.suivi/journal.md` (ignoré par git, dans le dossier principal) : le lire en début de session, le tenir à jour après chaque étape.
