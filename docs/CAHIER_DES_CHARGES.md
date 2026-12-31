# Obsidra (fork) : cahier des charges

Source de vérité du fork. Version du 2026-12-31. Ce que fait l'application est décrit dans [`guide.md`](guide.md) ; ici, seulement ce que le fork change et pourquoi.

## But

Obsidra est un gestionnaire de fichiers rapide et complet, mais jeune : un seul auteur, des paquets envoyés à la main, une CI qui n'a jamais tourné, un mode administrateur trop permissif et inutilisable sur NixOS. Le fork existe pour l'utiliser au quotidien en confiance :

1. savoir d'où vient chaque binaire ;
2. avoir un mode administrateur sûr, sur toutes les distributions ;
3. l'installer proprement sur NixOS ;
4. continuer à profiter des versions de l'original.

## Principes

- **Rester proche de l'original.** Un changement utile à tous est écrit pour pouvoir lui être proposé. Pas de refonte, pas de reformatage.
- **Même identité technique** : l'identifiant `io.github.maremon7415.Obsidra` est gardé. Le fork remplace le paquet d'origine, les deux ne s'installent pas ensemble. Réglages compatibles dans les deux sens.
- **Dire clairement que c'est un fork**, créditer l'auteur, garder la licence MIT.
- Aucune télémétrie, aucun accès réseau que l'utilisateur n'a pas demandé.

## Versions

`<version de l'original>.<numéro du fork>` : `0.3.1.1`, `0.3.1.2`, puis `0.3.2.1` après la fusion de la 0.3.2. Dans `Cargo.toml` : `0.3.1+1`.

## Jalon 0.3.1.1

| Issue | Résultat attendu |
|---|---|
| #1 | Environnement de développement, règles de travail, CI qui passe |
| #2 | deb, rpm, Arch, tar.gz, AppImage et flake construits par la CI depuis le tag, avec preuve d'origine |
| #3 | Mode administrateur : un mot de passe par visite, non réutilisable par un autre programme, sur toutes les distributions |

## Décisions

| Date | Décision |
|---|---|
| 2026-12-31 | Versions `0.3.1.X`, pour montrer la version héritée |
| 2026-12-31 | Doc et commentaires du code en anglais, comme l'original |
| 2026-12-31 | Jobs de PR sur les machines de GitHub ; runner du PC pour `main` et les tags seulement |
| 2026-12-31 | Paquets deb, rpm, Arch et AppImage construits sur les machines de GitHub : le runner du PC n'a pas Docker, volontairement |

## Hors périmètre

Nouvelles fonctions de l'application, nouveau nom ou identifiant, dépôts de paquets (AUR, PPA, Copr, nixpkgs), autres architectures que x86_64 pour les binaires publiés.
