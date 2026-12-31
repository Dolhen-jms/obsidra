---
name: stack
description: Stack technique privilégiée pour mes projets - Rust, Tauri 2, Svelte 5, Nix, CLI, démon, serveur web, outillage just / cargo-deny / git-cliff, CI. À utiliser pour démarrer un projet, choisir une techno ou une dépendance, ajouter une interface, un service ou un paquet Nix.
---

# Stack privilégiée

Par défaut, partir de là sans redemander. S'en écarter demande une raison, notée dans le cahier des charges.

## Choix

| Besoin | Choix | Vu dans |
|---|---|---|
| Langage | **Rust**, édition 2024, workspace cargo | les trois |
| Application de bureau | **Tauri 2 + Svelte 5 + TypeScript** (Vite, Vitest, svelte-check), **sans** SvelteKit | orca, noctiluca |
| Panneau du bureau | **Quickshell** (QML), vue seule, sans logique | cornix (prévu) |
| Service de fond | démon Rust + **socket Unix**, messages JSON `serde` | noctiluca, cornix |
| Appli web (VPS) | Axum + sqlx/SQLite, front SvelteKit statique | mirabelle |
| Paquet et dev | **flake Nix** : `nix develop`, paquet, modules NixOS / home-manager | les trois |
| Commandes | **just** : toute commande utile a sa recette | les trois |

- **iced** : frontend 100 % Rust prévu plus tard (orca, cornix), pas le choix de départ. D'où la règle du cœur sans UI.
- **Écartés** : egui (aspect outil de debug), Slint (licence), GPUI (API instable).
- Cible : **NixOS, Wayland (Hyprland)** d'abord. Isoler le propre à Linux (`cfg(target_os)`, `dirs`).

## Organisation

```
<app>/
├── crates/
│   ├── <app>-core/      # logique, types serde ; ni UI, ni matériel
│   ├── <app>-cli/       # binaire `<app>`
│   └── <app>-daemon/    # si service de fond
├── app/                 # Tauri, si fenêtre
│   └── ui/              # Svelte
├── nix/                 # package.nix, nixos.nix, home.nix
├── docs/CAHIER_DES_CHARGES.md   # source de vérité
├── .suivi/journal.md    # notes de Claude, ignoré par git
├── CLAUDE.md  README.md  TODO.md  LICENSE (MIT)
└── justfile  flake.nix  deny.toml  cliff.toml  rust-toolchain.toml
```

- Le cœur publie des types sérialisables ; fenêtre, CLI et panneau sont des clients interchangeables.
- **Démon = seul propriétaire** de la ressource (matériel, sessions). Fermer une interface n'annule jamais rien.
- Service systemd utilisateur quand c'est possible, jamais root.

## Dépendances

| Usage | Crate / paquet |
|---|---|
| Sérialisation | `serde`, `serde_json`, `toml` |
| Arguments CLI | `clap` (derive) |
| Erreurs | `thiserror` (bibliothèque), `anyhow` (binaire) |
| Asynchrone, HTTP | `tokio`, `reqwest` en `rustls-tls` |
| D-Bus, notifications | `zbus` |
| Fichiers surveillés | `notify` |
| Dates | `jiff` ; pas `chrono` (non maintenu, RUSTSEC-2026-0543) |
| Fichiers de test | `tempfile` |
| Markdown dans l'UI | `marked` + `dompurify` + `highlight.js` |

Peu de dépendances, crates.io seulement, licences permissives : `cargo deny check` tranche.

## Nix

- `nixpkgs` sur `nixos-unstable` ; exporter `packages`, `devShells`, `homeManagerModules.default`, et selon le besoin `nixosModules.default` et `checks`.
- Sans UI : **crane**, la CI lance `nix flake check` (cornix). Avec Tauri : `nix/package.nix`, CI Ubuntu + `just` (orca, noctiluca).
- `enable = false` ne laisse **rien** sur le système. Aucun avertissement d'évaluation.
- L'app entre dans `~/.mynix` comme input du flake. Ne jamais modifier `~/.mynix` ni lancer `switch` soi-même : proposer.

## CI (GitHub Actions)

Sur chaque PR vers `main` : fmt, clippy, tests, build, `cargo deny`. Dependabot sur cargo et actions. Jamais d'accès de GitHub au VPS.

## Pièges connus

- **WebKitGTK** : chaque image d'une animation redessine toute la fenêtre. Voir `style-ui`.
- **Wayland natif + WebKitGTK** : échelle cassée (Hyprland 0.56, WebKitGTK 2.54) ; Orca passe par XWayland.
- **XWayland** : une fenêtre masquée reste `visible` ; se fier au focus, pas à `document.hidden`.
- **inotify** : ne voit pas un lien symbolique dont la cible change plus haut dans le chemin.
- **udev** : `extraRules` sort en 99, trop tard pour `uaccess` ; numéroter la règle en `70-`.
- **Démon système** : pas de bus de session, donc pas de notification directe ; passer par un client utilisateur.

## Démarrer un projet

Copier `modeles/` à la racine (remplacer `__APP__` dans le `justfile`), puis « Nouveau dépôt » du skill `git-github`. Prendre `flake.nix` et la CI du projet le plus proche : noctiluca (avec fenêtre) ou cornix (sans).
