---
name: release
description: Versionnement et publication de mes projets - SemVer, bump, CHANGELOG git-cliff, PR de release, tag, GitHub release, mise à jour dans ~/.mynix. À utiliser pour décider d'un numéro de version, préparer ou publier une release, ou modifier le plan des jalons.
---

# Versions et releases

Claude gère le plan de versions, les branches, les bumps et les tags **sans demander**. Seule la fusion dans `main` revient à l'utilisateur. Règles de PR et de commit : skill `git-github`.

## Numéro de version

- **SemVer**, en `0.x` jusqu'à la v1.0 : un jalon du cahier des charges = mineur, un correctif = patch.
- Une rupture d'option d'un module Nix monte la mineure (en 0.x), et le CHANGELOG dit quoi changer dans `~/.mynix`.
- Une seule version pour tout le workspace.
- Les jalons vivent dans `docs/CAHIER_DES_CHARGES.md`. Si le plan change : le mettre à jour, ainsi que `.claude/github.conf`.

## Publier

Quand toutes les issues de la milestone sont fermées :

1. Rejouer toutes les vérifications (`just check-all` si la recette existe, sinon `just ci`).
2. `just release X.Y.Z` : branche `chore/release-vX.Y.Z`, bump, `CHANGELOG.md` (`git cliff --tag vX.Y.Z`), commit `chore: release vX.Y.Z`, PR vers `main`.
   Contrôler que le bump touche **tous** les fichiers présents : `Cargo.toml`, `Cargo.lock`, `app/tauri.conf.json`, `app/ui/package.json` et son lock.
3. **L'utilisateur fusionne.**
4. `just tag X.Y.Z` : tag annoté sur `main`, poussé. Jamais de tag hors de `main`.
5. GitHub release : si `.github/workflows/release.yml` existe, le tag la crée, ne rien faire. Sinon `gh release create vX.Y.Z --notes-from-tag`.
6. Fermer la milestone, noter dans `.suivi/journal.md`.
7. **Proposer, sans l'appliquer**, la mise à jour de l'input dans `~/.mynix`.

Recettes `just release` / `just tag` absentes : les reprendre du modèle `justfile` du skill `stack`.
