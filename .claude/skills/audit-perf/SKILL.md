---
name: audit-perf
description: Audit de performances d'une application - mesure au repos et en usage (processeur, carte graphique, réveils, mémoire et fuites, disque, processus lancés), recherche des causes dans le code, correction et remesure. À utiliser avant une release, quand une appli rame, chauffe, vide la batterie ou prend trop de mémoire, ou si l'utilisateur demande un audit de perfs.
---

# Audit de performances

But : repérer les **gros défauts**, pas gagner quelques pour cent. Une appli au repos ne doit presque rien coûter.

`audit.py` (à côté de ce fichier) lit seulement `/proc` : rien à installer, pas de `sudo`.

```bash
A=.claude/skills/audit-perf/audit.py
$A mesure orca-app                         # au repos, 60 s
$A mesure orca-app --usage                 # pendant qu'on s'en sert
$A mesure orca-app --duree 600 --json f    # fuite mémoire, résultat enregistré
$A mesure orca-app --avant f               # comparer après correction
$A commande -- target/release/cornix --version   # temps d'une CLI (10 lancements)
$A code .                                  # causes classiques dans les sources
```

La cible est une partie du nom du processus, ou un PID. Ses enfants (WebKit…) sont comptés. Vérifier dans la sortie que les processus listés sont les bons. Code de sortie : 0 rien de grave, 1 gros défaut, 2 mesure impossible.

## Méthode

1. **Version release**, jamais `debug` ni `tauri dev`. Une seule copie ouverte. Pas de compilation en cours.
2. **Au repos** : fenêtre ouverte, personne n'y touche, 60 s. Recommencer fenêtre masquée, puis démon seul. « Au repos » veut dire sans données qui arrivent : Orca, par exemple, travaille tant qu'une session Claude écrit.
3. **En usage** : demander à l'utilisateur d'utiliser l'appli, ou charger le plus gros cas réel (longue conversation, longue liste), en lecture seule. Ne déclencher soi-même aucune action réelle (envoi de prompt, matériel, appel d'API payant).
4. **Fuite** : 10 min avec `--duree 600`. Une minute ne montre que les grosses fuites ; la mémoire qui monte au démarrage puis se stabilise n'en est pas une.
5. **Remesurer** avant d'annoncer un défaut : il doit se voir deux fois.

`commande` exécute vraiment la commande : seulement une commande sans effet (`--version`, `ls`, `status`).
Démon d'un autre utilisateur (cornix) : relevé partiel ; proposer la commande `sudo`, ne pas la lancer.

## Seuils

| Mesure | Au repos : à surveiller / gros défaut | En usage |
|---|---|---|
| Processeur (% d'un coeur) | 1 / 5 | 30 / 100 |
| Carte graphique (%) | 1 / 5 | 20 / 50 |
| Réveils par seconde | 200 / 1000 | - |
| Mémoire (Mo) | 400 / 800 | 500 / 1000 |
| Mémoire qui monte (Mo/min) | 2 / 10 | - |
| Lecture, cache compris (Mo/s) | 0,5 / 5 | 20 / 100 |
| Ecriture disque (Ko/s) | 10 / 200 | 1000 / 10000 |
| Processus lancés par minute | 6 / 60 | 60 / 300 |
| Fichiers ou threads en plus par minute | 2 / 20 | 20 / 100 |
| Commande CLI (ms) | 200 / 1000 | |

Ce sont des repères : un pic bref en usage (gros fichier chargé) est normal. Les processus très brefs échappent au décompte, mais leur temps processeur est compté. Repère mesuré : Orca 1.0.0-rc.1, fenêtre ouverte et sessions Claude actives, 0,7 à 1,7 %, 210 à 390 réveils/s, 240 Mo.

## Trouver la cause

Partir du thread le plus actif, puis lire les pistes de `audit.py code` : ce sont des endroits **à relire**, pas des fautes.

| Symptôme | Cause probable | Correction |
|---|---|---|
| Processeur ou carte graphique au repos, `WebKitWebProces` | Animation infinie, horloge, liste entière redessinée | Voir `style-ui` ; ne mettre à jour que ce qui change ; `{#each}` avec clé |
| Processeur, processus Rust | Boucle qui interroge, parsing répété | `notify`, socket ou canal bloquant ; mettre le résultat en cache |
| Beaucoup de réveils | Minuterie trop rapide | Attendre un évènement ; sinon 1 s ou plus, et rien fenêtre cachée |
| Lecture élevée | Gros fichier relu en entier à chaque changement | Lire depuis la dernière position, regrouper les évènements |
| Ecriture au repos | Etat ou log réécrit sans changement | Ecrire si ça a changé, au plus toutes les quelques secondes |
| Mémoire qui monte | Historique sans limite, canal `unbounded`, écouteurs non retirés | Borner ; nettoyer au démontage |
| Processus lancés | Commande externe (`hyprctl`, `git`…) en boucle | Socket ou bibliothèque, ou bien un cache |
| Fichiers ou threads en plus | Connexion jamais fermée, thread par évènement | Fermer ; un seul thread avec une file |
| CLI lente | Tout est chargé au démarrage | Charger à la demande |

Pour aller plus loin : `strace -c -f -p <PID>` quelques secondes (ralentit l'appli ; peut être refusé par le noyau, alors proposer la commande `sudo`), ou `nix shell nixpkgs#perf -c perf top -p <PID>`, `nix shell nixpkgs#heaptrack`.

## Corriger

- **Auditer n'est pas corriger** : rendre le bilan d'abord. Puis une issue et une branche `fix/…` par défaut retenu (skill `git-github`).
- Prouver le gain : même mesure, même durée, avec `--avant`. Pas de gain net -> on retire la modification.
- **Test de non-régression sur la cause, pas sur le temps** : « aucune animation infinie », « le fichier n'est lu qu'une fois », « aucun message si rien n'a changé ». Un test chronométré échoue au hasard en CI ; l'audit ne va donc pas dans `just ci`.

## Bilan

Court, en mots simples : le verdict, le tableau des mesures, puis par défaut ce que l'utilisateur ressent, la cause (`fichier:ligne`) et la correction recommandée. Séparer ce qui est **mesuré** de ce qui est **supposé**, et dire ce qui n'a pas été mesuré. Le noter dans `.suivi/journal.md`.
