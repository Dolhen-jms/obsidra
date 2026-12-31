#!/usr/bin/env python3
"""Audit de performances d'une appli : lecture de /proc seulement, aucune dépendance (Linux).

Sortie : 0 rien de grave, 1 gros défaut, 2 mesure impossible.
"""
import argparse
import json
import os
import re
import resource
import statistics
import subprocess
import sys
import time
from pathlib import Path

HZ = os.sysconf("SC_CLK_TCK")
BON, SURVEILLER, DEFAUT = "[ok]", "[!]", "[X]"
MO = 1024 * 1024

# clé: (libellé, unité, seuils au repos, seuils en usage). Seuils = (à surveiller, gros défaut).
MESURES = {
    "cpu": ("Processeur", "% d'un coeur", (1, 5), (30, 100)),
    "gpu": ("Carte graphique", "%", (1, 5), (20, 50)),
    "reveils": ("Réveils", "/s", (200, 1000), None),
    "memoire": ("Mémoire (PSS)", "Mo", (400, 800), (500, 1000)),
    "croissance": ("Mémoire qui monte", "Mo/min", (2, 10), None),
    "lecture": ("Lecture, cache compris", "Mo/s", (0.5, 5), (20, 100)),
    "ecriture": ("Ecriture disque", "Ko/s", (10, 200), (1000, 10000)),
    "lances": ("Processus lancés (vus)", "/min", (6, 60), (60, 300)),
    "fichiers": ("Fichiers ouverts en plus", "/min", (2, 20), (20, 100)),
    "fils": ("Threads en plus", "/min", (2, 20), (20, 100)),
}


def lire(chemin):
    """None si le fichier a disparu ou appartient à un autre utilisateur."""
    try:
        return Path(chemin).read_text(errors="replace")
    except OSError:
        return None


def lister(chemin):
    try:
        return os.listdir(chemin)
    except OSError:
        return None


def stat(chemin):
    texte = lire(chemin)
    if not texte or ")" not in texte:
        return None
    # Le nom, entre parenthèses, peut contenir des espaces.
    debut, reste = texte.rsplit(")", 1)
    c = reste.split()
    return {
        "nom": debut.split("(", 1)[1], "etat": c[0], "parent": int(c[1]),
        "cpu": int(c[11]) + int(c[12]), "cpu_enfants": int(c[13]) + int(c[14]),
        "ne": int(c[19]),
    }


def processus():
    res = {}
    for d in lister("/proc") or []:
        if d.isdigit() and (s := stat(f"/proc/{d}/stat")) and s["etat"] != "Z":
            res[int(d)] = s
    return res


def ancetres(pid, tous):
    res = set()
    while pid in tous and pid not in res:
        res.add(pid)
        pid = tous[pid]["parent"]
    return res


def choisir(cible, tous):
    """Racines : le PID donné, ou les processus dont le nom contient la cible."""
    if cible.isdigit():
        return {int(cible)} & set(tous)
    res = set()
    for pid, s in tous.items():
        argv = (lire(f"/proc/{pid}/cmdline") or "").split("\0")
        noms = {s["nom"], os.path.basename(argv[0])}
        if any(cible.lower() in n.lower() for n in noms):
            res.add(pid)
    return res - ancetres(os.getpid(), tous)


def famille(racines, tous):
    res = {p for p in racines if p in tous}
    while True:
        plus = {p for p, s in tous.items() if s["parent"] in res} - res - {os.getpid()}
        if not plus:
            return res
        res |= plus


def champ(texte, nom):
    m = re.search(rf"^{re.escape(nom)}:\s*(\d+)", texte or "", re.M)
    return int(m[1]) if m else None


def releve_fils(pid):
    """tid -> (nom, cpu, réveils) : c'est le nom du thread qui met sur la piste."""
    res = {}
    for t in lister(f"/proc/{pid}/task") or []:
        s = stat(f"/proc/{pid}/task/{t}/stat")
        if s:
            v = champ(lire(f"/proc/{pid}/task/{t}/status"), "voluntary_ctxt_switches")
            res[int(t)] = (s["nom"], s["cpu"], v or 0)
    return res


def releve_io(pid):
    t = lire(f"/proc/{pid}/io")
    if not t:
        return None
    return champ(t, "rchar"), max(0, champ(t, "write_bytes") - champ(t, "cancelled_write_bytes"))


def releve_memoire(pid):
    """Octets. PSS si lisible (mémoire partagée comptée une fois), sinon RSS."""
    pss = champ(lire(f"/proc/{pid}/smaps_rollup"), "Pss")
    if pss is not None:
        return pss * 1024, True
    return (champ(lire(f"/proc/{pid}/status"), "VmRSS") or 0) * 1024, False


def releve_gpu(pids):
    """(client, moteur) -> ns. Un même client apparaît sous plusieurs descripteurs."""
    res = {}
    for pid in pids:
        for fd in lister(f"/proc/{pid}/fd") or []:
            try:
                if not os.readlink(f"/proc/{pid}/fd/{fd}").startswith("/dev/dri/"):
                    continue
            except OSError:
                continue
            t = lire(f"/proc/{pid}/fdinfo/{fd}") or ""
            client = re.search(r"drm-client-id:\s*(\d+)", t)
            carte = re.search(r"drm-pdev:\s*(\S+)", t)
            for moteur, ns in re.findall(r"^drm-engine-(?!capacity)(\S+):\s*(\d+) ns", t, re.M):
                cle = (carte and carte[1], client and client[1], moteur)
                res[cle] = max(res.get(cle, 0), int(ns))
    return res


class Suivi:
    """Cumule les écarts entre relevés, même si des processus naissent ou meurent entre deux."""

    def __init__(self, racines):
        self.racines = set(racines)
        self.vus = {}  # pid -> dernier relevé
        self.cumul = {}  # pid -> {"nom", "cpu"}
        self.par_fil = {}
        self.cpu = self.reveils = self.lu = self.ecrit = self.lances = 0
        self.connus = set(racines)
        self.io_illisible = False

    def relever(self, premier=False):
        tous = processus()
        pids = famille(self.racines, tous)
        # Un enfant dont le parent meurt est rattaché ailleurs : on le garde.
        pids |= {p for p, v in self.vus.items() if p in tous and tous[p]["ne"] == v["ne"]}
        if not pids:
            return None
        self.connus |= pids
        # Temps des enfants déjà terminés, dont ceux trop brefs pour être vus.
        enfants = 0
        for p, v in self.vus.items():
            if p not in pids:
                enfants -= v["cpu"]
        for p in pids:
            s = tous[p]
            avant = self.vus.get(p)
            if avant:
                enfants += s["cpu_enfants"] - avant["cpu_enfants"]
            elif not premier:
                self.lances += 1
            zero = avant is None and not premier  # né pendant la mesure : tout compte
            base = avant or (dict(s, fils={}, io=(0, 0)) if not zero else
                             {"cpu": 0, "fils": {}, "io": (0, 0)})
            d = s["cpu"] - base["cpu"]
            self.cpu += d
            c = self.cumul.setdefault(p, {"nom": s["nom"], "cpu": 0})
            c["cpu"] += d
            fils = releve_fils(p)
            for t, (nom, cpu, rev) in fils.items():
                _, cpu0, rev0 = base["fils"].get(t, (nom, 0, 0))
                if premier or rev < rev0:
                    continue
                self.reveils += rev - rev0
                f = self.par_fil.setdefault(f"{s['nom']} / {nom}", [0, 0])
                f[0] += max(0, cpu - cpu0)
                f[1] += rev - rev0
            io = releve_io(p)
            if io is None:
                self.io_illisible = True
            elif not premier:
                io0 = base["io"] or io
                self.lu += max(0, io[0] - io0[0])
                self.ecrit += max(0, io[1] - io0[1])
            self.vus[p] = dict(s, fils=fils, io=io)
        for p in [p for p in self.vus if p not in pids]:
            del self.vus[p]
        self.cpu += max(0, enfants)
        return pids


def compter(pids):
    fd = [len(x) for p in pids if (x := lister(f"/proc/{p}/fd")) is not None]
    fils = [len(x) for p in pids if (x := lister(f"/proc/{p}/task")) is not None]
    return sum(fd), sum(fils)


def mesurer(cible, duree):
    tous = processus()
    racines = choisir(cible, tous)
    if not racines:
        print(f"Aucun processus « {cible} » : lancer l'appli d'abord, ou donner son PID.", file=sys.stderr)
        sys.exit(2)
    suivi = Suivi(racines)
    pids = suivi.relever(premier=True)
    if not pids:
        sys.exit("processus disparu")
    print(f"Mesure de {cible} ({len(pids)} processus) pendant {duree} s…", file=sys.stderr)
    debut = time.monotonic()
    gpu0 = releve_gpu(pids)
    fd0, fils0 = compter(pids)
    memoires, prochain, pss = [], 0.0, True
    while (t := time.monotonic() - debut) < duree:
        if t >= prochain:  # smaps_rollup coûte un peu : toutes les 5 s suffit
            m = [releve_memoire(p) for p in pids]
            memoires.append((t, sum(x[0] for x in m) / MO))
            pss = pss and all(x[1] for x in m)
            prochain = t + 5
        time.sleep(min(1, max(0.05, duree - t)))
        nouveaux = suivi.relever()
        if nouveaux is None:
            print("L'appli s'est arrêtée pendant la mesure.", file=sys.stderr)
            sys.exit(2)
        pids = nouveaux
    ecoule = time.monotonic() - debut
    minutes = ecoule / 60
    gpu1 = releve_gpu(pids)
    fd1, fils1 = compter(pids)
    valeurs = {
        "cpu": suivi.cpu / HZ / ecoule * 100,
        "reveils": suivi.reveils / ecoule,
        "memoire": statistics.median(m for _, m in memoires),
        "lances": suivi.lances / minutes,
        "fichiers": max(0, fd1 - fd0) / max(1, minutes),
        "fils": max(0, fils1 - fils0) / max(1, minutes),
    }
    if gpu0 or gpu1:
        ns = sum(max(0, v - gpu0.get(k, 0)) for k, v in gpu1.items())
        valeurs["gpu"] = ns / 1e9 / ecoule * 100
    if not suivi.io_illisible:
        valeurs["lecture"] = suivi.lu / MO / ecoule
        valeurs["ecriture"] = suivi.ecrit / 1024 / ecoule
    if ecoule >= 60:  # plus court, le bruit l'emporte
        moitie = len(memoires) // 2
        a, b = memoires[:moitie], memoires[moitie:]
        dt = statistics.mean(t for t, _ in b) - statistics.mean(t for t, _ in a)
        ecart = statistics.median(m for _, m in b) - statistics.median(m for _, m in a)
        valeurs["croissance"] = max(0, ecart / dt * 60)

    avert = []
    for p in pids:
        try:
            if "/target/debug/" in os.readlink(f"/proc/{p}/exe"):
                avert.append("build debug : mesure sans valeur, relancer la version release")
        except OSError:
            pass
    if not pss:
        avert.append("processus d'un autre utilisateur : mémoire surestimée, relevé incomplet")
    if "lecture" not in valeurs:
        avert.append("lectures et écritures disque illisibles (autre utilisateur)")
    if "gpu" not in valeurs:
        avert.append("carte graphique non mesurée (aucun descripteur lisible)")
    if "croissance" not in valeurs:
        avert.append("moins de 60 s : fuite mémoire non vérifiée")

    fils = sorted(suivi.par_fil.items(), key=lambda x: (x[1][0], x[1][1]), reverse=True)
    return {
        "cible": cible, "duree": round(ecoule, 1),
        "valeurs": {k: round(v, 2) for k, v in valeurs.items()},
        "processus": sorted(
            ({"pid": p, "nom": c["nom"], "cpu": round(c["cpu"] / HZ / ecoule * 100, 2)}
             for p, c in suivi.cumul.items()), key=lambda x: -x["cpu"]),
        "fils": [{"nom": n, "cpu": round(c / HZ / ecoule * 100, 2), "reveils": round(r / ecoule, 1)}
                 for n, (c, r) in fils],
        "avertissements": sorted(set(avert)),
    }


def verdict(valeur, seuils):
    if seuils is None:
        return ""
    return DEFAUT if valeur > seuils[1] else SURVEILLER if valeur > seuils[0] else BON


def afficher(r, usage, avant):
    print(f"\n{r['cible']} : {'en usage' if usage else 'au repos'}, {r['duree']} s\n")
    pire = BON
    for cle, (nom, unite, repos, actif) in MESURES.items():
        if cle not in r["valeurs"]:
            continue
        v = r["valeurs"][cle]
        note = verdict(v, actif if usage else repos)
        if note == DEFAUT or (note == SURVEILLER and pire == BON):
            pire = note
        ligne = f"{note:5}{nom:26}{v:10.2f} {unite}"
        if avant and cle in avant["valeurs"]:
            ligne += f"   (avant : {avant['valeurs'][cle]:.2f})"
        print(ligne)
    print("\nProcessus et threads les plus actifs :")
    for p in r["processus"][:5]:
        print(f"  {p['cpu']:6.2f} %             {p['nom']} ({p['pid']})")
    for f in sorted(r["fils"], key=lambda f: (-f["cpu"], -f["reveils"]))[:4]:
        print(f"  {f['cpu']:6.2f} %  {f['reveils']:7.1f} rév/s  {f['nom']}")
    bavard = max(r["fils"], key=lambda f: f["reveils"], default=None)
    if bavard:
        print(f"  le plus réveillé : {bavard['nom']} ({bavard['reveils']}/s)")
    for a in r["avertissements"]:
        print(f"note : {a}")
    print("\nVerdict :", {BON: "rien à signaler", SURVEILLER: "à surveiller", DEFAUT: "GROS DEFAUT"}[pire])
    return 1 if pire == DEFAUT else 0


def commande(args, fois):
    """Temps et mémoire d'une commande qui se termine (CLI)."""
    temps = []
    for _ in range(fois):
        t = time.monotonic()
        try:
            code = subprocess.run(args, stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL).returncode
        except OSError as e:
            print(f"Lancement impossible : {e}", file=sys.stderr)
            return 2
        temps.append((time.monotonic() - t) * 1000)
        if code:
            print(f"La commande a échoué (code {code}).", file=sys.stderr)
            return 2
    u = resource.getrusage(resource.RUSAGE_CHILDREN)
    mediane = statistics.median(temps)
    note = verdict(mediane, (200, 1000))
    print(f"{note} médiane {mediane:.1f} ms, pire {max(temps):.1f} ms, "
          f"processeur {(u.ru_utime + u.ru_stime) / fois * 1000:.0f} ms, mémoire au plus {u.ru_maxrss / 1024:.0f} Mo")
    return 1 if note == DEFAUT else 0


# Pistes à relire, pas des fautes : (extensions, motif, pourquoi)
PISTES = [
    ({".css", ".svelte", ".html"}, r"animation[^;]*\binfinite\b|iteration-count:\s*infinite",
     "animation infinie : redessine toute la fenêtre à chaque image"),
    ({".css", ".svelte"}, r"backdrop-filter|filter:\s*blur", "flou : cher à dessiner"),
    ({".ts", ".js", ".svelte"}, r"\bsetInterval\(", "minuterie : s'arrête-t-elle fenêtre cachée ou démontée ?"),
    ({".ts", ".js", ".svelte"}, r"\brequestAnimationFrame\(", "boucle d'images : s'arrête-t-elle ?"),
    ({".rs"}, r"from_millis\(\s*\d{1,3}\s*\)", "délai sous la seconde : dans une boucle, réveille sans arrêt"),
    ({".rs"}, r"\binterval(_at)?\(", "tâche périodique : utile au repos ?"),
    ({".rs"}, r"thread::sleep\(", "attente : bloque l'exécuteur en async, interroge en boucle sinon"),
    ({".rs"}, r"yield_now\(|spin_loop\(|\.try_recv\(", "attente active possible"),
    ({".rs"}, r"unbounded(_channel)?(::<[^>]*>)?\(", "file sans limite : la mémoire peut monter"),
    ({".rs"}, r"mem::forget\(|Box::leak\(", "mémoire jamais rendue"),
    ({".rs"}, r"refresh_all\(|System::new_all\(", "relève tout le système"),
    ({".qml"}, r"repeat:\s*true|Animation\.Infinite", "minuterie ou animation sans fin"),
    ({".qml"}, r"\binterval:\s*\d{1,3}\b", "minuterie sous la seconde"),
]
IGNORES = {"target", "node_modules", "dist", "build", "result", "tests", "gen", "docs"}


def code(dossier):
    if not os.path.isdir(dossier):
        print(f"Dossier introuvable : {dossier}", file=sys.stderr)
        return 2
    trouve = {}
    for racine, dossiers, fichiers in os.walk(dossier):
        dossiers[:] = sorted(d for d in dossiers if d not in IGNORES and not d.startswith("."))
        for f in sorted(fichiers):
            ext = os.path.splitext(f)[1]
            if ".test." in f or not any(ext in p[0] for p in PISTES):
                continue
            chemin = os.path.join(racine, f)
            for n, ligne in enumerate((lire(chemin) or "").splitlines(), 1):
                # Tests Rust en fin de fichier ; `#[cfg(test)]` seul peut ne viser qu'une fonction.
                if ext == ".rs" and re.match(r"(pub(\(\w+\))? )?mod tests\b", ligne):
                    break
                if ligne.strip().startswith(("//", "/*", "*")):
                    continue
                for exts, motif, pourquoi in PISTES:
                    if ext in exts and re.search(motif, ligne):
                        trouve.setdefault(pourquoi, []).append(
                            f"{os.path.relpath(chemin, dossier)}:{n}: {ligne.strip()[:90]}")
    for pourquoi, lignes in trouve.items():
        print(f"\n{pourquoi}")
        for x in lignes:
            print(f"  {x}")
    print(f"\n{sum(map(len, trouve.values()))} piste(s) à relire.")
    return 0


def main():
    a = argparse.ArgumentParser(description="Audit de performances d'une appli")
    sous = a.add_subparsers(dest="action", required=True)
    m = sous.add_parser("mesure", help="appli en marche, avec ses processus enfants")
    m.add_argument("cible", help="nom (ou partie du nom) ou PID")
    m.add_argument("--duree", type=int, default=60, help="secondes (60)")
    m.add_argument("--usage", action="store_true", help="appli utilisée pendant la mesure (sinon : au repos)")
    m.add_argument("--json", metavar="FICHIER", help="enregistre le résultat")
    m.add_argument("--avant", metavar="FICHIER", help="compare à un résultat enregistré")
    c = sous.add_parser("commande", help="temps d'une commande qui se termine ; elle est vraiment exécutée")
    c.add_argument("--fois", type=int, default=10)
    c.add_argument("args", nargs=argparse.REMAINDER)
    k = sous.add_parser("code", help="causes classiques dans les sources")
    k.add_argument("dossier", nargs="?", default=".")
    o = a.parse_args()
    if o.action == "code":
        return code(o.dossier)
    if o.action == "commande":
        args = o.args[1:] if o.args[:1] == ["--"] else o.args
        if not args or o.fois < 1:
            a.error("commande manquante, ou --fois inférieur à 1")
        return commande(args, o.fois)
    if o.duree < 5:
        a.error("--duree : 5 s au moins")
    avant = None
    if o.avant:
        try:
            avant = json.loads(Path(o.avant).read_text())
        except (OSError, ValueError) as e:
            a.error(f"--avant illisible : {e}")
    r = mesurer(o.cible, o.duree)
    r["mode"] = "usage" if o.usage else "repos"
    if avant and avant.get("mode") != r["mode"]:
        r["avertissements"].append("comparaison entre repos et usage : sans valeur")
    if o.json:
        Path(o.json).write_text(json.dumps(r, ensure_ascii=False, indent=1))
    return afficher(r, o.usage, avant)


if __name__ == "__main__":
    sys.exit(main())
