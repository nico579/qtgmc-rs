"""Schémas de docs/comprendre.md et de docs/essais.md, écrits en SVG dans docs/img, et
dans docs/img/en pour leurs versions anglaises.

    python tools/schemas.py                     refait tous les schémas
    python tools/schemas.py peigne recherche    ne refait que ceux-là

Une fonction par schéma. Les nombres montrés sont calculés ici, par les mêmes
formules que le programme, pour qu'un exemple ne puisse pas mentir. Trois
couleurs, choisies pour rester distinctes à tous les yeux : bleu pour la trame ou
l'image présente, orange pour sa voisine, vert pour le résultat. Les schémas
animés se lisent aussi à l'arrêt : c'est ce que voit une page imprimée, ou un
lecteur qui a demandé à son système moins de mouvement.
"""
import html
import math
import os
import re
import sys

from schemas_en import ANGLAIS

IMG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "docs", "img")
ENCRE, GRIS, FILET, FOND = "#191919", "#666666", "#d9d6cf", "#ffffff"
BLEU, ORANGE, VERT = "#257de0", "#f47230", "#00b894"
SCHEMAS = {}
LANGUE = "fr"


def dit(contenu):
    """Le texte dans la langue du schéma. La phrase française sert de clé, comme chez
    gettext : une étiquette qu'on change sans la traduire arrête l'outil."""
    if LANGUE == "fr":
        return contenu
    if not re.search("[a-z]{2}|[à-ÿ]", contenu):  # un calcul ou un sigle : seule la virgule change
        return contenu.replace(",", ".")
    return ANGLAIS[contenu]


def schema(largeur, hauteur, titre, description, style=""):
    """Décorateur : la fonction rend le corps du SVG, ceci l'enveloppe et l'écrit."""

    def enveloppe(f):
        def ecrit():
            nom = f.__name__.replace("_", "-")
            svg = (
                f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {largeur} {hauteur}" width="{largeur}" '
                f'height="{hauteur}" role="img" aria-labelledby="titre description">\n'
                f'<title id="titre">{html.escape(dit(titre))}</title>\n<desc id="description">{html.escape(dit(description))}</desc>\n'
                "<style>\n"
                f"text{{font:14px system-ui,-apple-system,'Segoe UI',Roboto,sans-serif;fill:{ENCRE}}}\n"
                f".petit{{font-size:12px;fill:{GRIS}}} .fort{{font-weight:600}} .nombre{{font-variant-numeric:tabular-nums}}\n"
                f"{style}"
                "@media (prefers-reduced-motion:reduce){*{animation:none!important}}\n</style>\n"
                '<defs><marker id="pointe" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="7" markerHeight="7" '
                'orient="auto-start-reverse"><path d="M0 0L8 4L0 8z" fill="context-stroke"/></marker></defs>\n'
                f'<rect x=".5" y=".5" width="{largeur - 1}" height="{hauteur - 1}" rx="10" fill="{FOND}" stroke="{FILET}"/>\n'
                f"{f()}\n</svg>\n"
            )
            dossier = IMG if LANGUE == "fr" else os.path.join(IMG, LANGUE)
            os.makedirs(dossier, exist_ok=True)
            with open(os.path.join(dossier, nom + ".svg"), "w", encoding="utf-8", newline="\n") as fichier:
                fichier.write(svg)

        SCHEMAS[f.__name__.replace("_", "-")] = ecrit
        return f

    return enveloppe


# ---------------------------------------------------------------- les briques


def n(x):
    """Un nombre court : 12 plutôt que 12.0."""
    return f"{x:.2f}".rstrip("0").rstrip(".")


def virgule(x):
    """Un nombre écrit à la française : 140,6."""
    return f"{x:.1f}".rstrip("0").rstrip(".").replace(".", ",")


def rect(x, y, l, h, fond, **attributs):
    extra = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in attributs.items())
    return f'<rect x="{n(x)}" y="{n(y)}" width="{n(l)}" height="{n(h)}" fill="{fond}"{extra}/>'


def texte(x, y, contenu, ancre="start", classe=""):
    c = f' class="{classe}"' if classe else ""
    return f'<text x="{n(x)}" y="{n(y)}" text-anchor="{ancre}"{c}>{html.escape(dit(contenu))}</text>'


def trait(x1, y1, x2, y2, couleur=GRIS, epaisseur=1.5, fleche=False, **attributs):
    extra = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in attributs.items())
    pointe = ' marker-end="url(#pointe)"' if fleche else ""
    return f'<line x1="{n(x1)}" y1="{n(y1)}" x2="{n(x2)}" y2="{n(y2)}" stroke="{couleur}" stroke-width="{epaisseur}"{pointe}{extra}/>'


def chemin(d, couleur=GRIS, epaisseur=2, fond="none", fleche=False, **attributs):
    extra = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in attributs.items())
    pointe = ' marker-end="url(#pointe)"' if fleche else ""
    return f'<path d="{d}" fill="{fond}" stroke="{couleur}" stroke-width="{epaisseur}"{pointe}{extra}/>'


def rond(x, y, r, fond, **attributs):
    extra = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in attributs.items())
    return f'<circle cx="{n(x)}" cy="{n(y)}" r="{n(r)}" fill="{fond}"{extra}/>'


def groupe(contenu, dx=0, dy=0, **attributs):
    extra = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in attributs.items())
    pose = f' transform="translate({n(dx)},{n(dy)})"' if dx or dy else ""
    return f"<g{pose}{extra}>{contenu}</g>"


def gris(v):
    v = max(0, min(255, round(v)))
    return f"#{v:02x}{v:02x}{v:02x}"


def pixels(x, y, cote, valeurs, nombres=True):
    """Un tableau de pixels, chacun de son gris, avec sa valeur dedans."""
    o = []
    for j, rangee in enumerate(valeurs):
        for i, v in enumerate(rangee):
            px, py = x + i * cote, y + j * cote
            if v is None:
                o.append(rect(px + 1, py + 1, cote - 2, cote - 2, FOND, stroke=GRIS, stroke_dasharray="3 3"))
                if nombres:
                    o.append(texte(px + cote / 2, py + cote / 2 + 5, "?", "middle"))
                continue
            o.append(rect(px + 1, py + 1, cote - 2, cote - 2, gris(v), stroke=FILET, stroke_width=0.5))
            if nombres:
                encre = ENCRE if v > 125 else "#ffffff"
                o.append(f'<text x="{n(px + cote / 2)}" y="{n(py + cote / 2 + 4)}" text-anchor="middle" '
                         f'style="font-size:{min(13, cote * 0.42):.0f}px;fill:{encre}">{v}</text>')
    return "".join(o)


def barres(x, y, largeur, hauteur, valeurs, haut, couleur, etiquettes=None, part=0.62):
    """Des barres posées sur une ligne de base, coins arrondis en haut."""
    pas = largeur / len(valeurs)
    o = [trait(x, y, x + largeur, y, FILET, 1)]
    for i, v in enumerate(valeurs):
        h = hauteur * v / haut
        px, l = x + pas * (i + (1 - part) / 2), pas * part
        if h > 0.5:
            r = min(4, l / 2, h)
            o.append(f'<path d="M{n(px)} {n(y)}V{n(y - h + r)}q0 {n(-r)} {n(r)} {n(-r)}h{n(l - 2 * r)}q{n(r)} 0 {n(r)} {n(r)}V{n(y)}z" '
                     f'fill="{couleur[i] if isinstance(couleur, list) else couleur}"/>')
        if etiquettes and etiquettes[i]:
            o.append(texte(px + l / 2, y - h - 6, etiquettes[i], "middle", "petit nombre"))
    return "".join(o)


def courbe(points, couleur, epaisseur=2, **attributs):
    return chemin("M" + "L".join(f"{n(x)} {n(y)}" for x, y in points), couleur, epaisseur, stroke_linejoin="round", **attributs)


def gaussienne(x, somme=1):
    """La cloche de Gauss, d'écart type 1 : celui des poids 1, 4, 6, 4, 1 quand l'unité est une image."""
    return somme * math.exp(-x * x / 2) / math.sqrt(2 * math.pi)


# ---------------------------------------------------------------- 1. le problème


@schema(
    680, 238, "Le peigne de l'entrelacement",
    "Un disque se déplace. La trame du haut le voit à un instant, la trame du bas un cinquantième de seconde plus tard, un "
    "peu plus loin. Réunies, elles montrent un disque aux bords en peigne ; quand il s'arrête, le peigne disparaît.",
    ".va{transform:translateX(26px);animation:va 7s ease-in-out infinite alternate}\n"
    ".va.tard{transform:translateX(44px);animation-delay:-.6s}\n"
    "@keyframes va{0%,14%{transform:translateX(0)}86%,100%{transform:translateX(88px)}}\n",
)
def peigne():
    l, lignes, pas = 200, 14, 11
    h = lignes * pas

    def rangs(impair):
        return "".join(rect(0, k * pas, l, pas, "#000") for k in range(lignes) if k % 2 == impair)

    clips = "".join(f'<clipPath id="{nom}">{rangs(i)}</clipPath>' for i, nom in enumerate(("haut", "bas")))

    def trame(nom, fond, couleur, classe):
        return groupe(rect(0, 0, l, h, fond) + f'<circle class="{classe}" cx="56" cy="{h / 2:.0f}" r="46" fill="{couleur}"/>', clip_path=f"url(#{nom})")

    haut = trame("haut", "#e8f1fc", BLEU, "va")
    bas = trame("bas", "#fdeee6", ORANGE, "va tard")
    cadre = rect(0, 0, l, h, "none", stroke=FILET)
    o = [f"<defs>{clips}</defs>"]
    for x, contenu, titre, sous in (
        (20, haut, "Trame du haut", "une ligne sur deux"),
        (240, bas, "Trame du bas", "un cinquantième de seconde après"),
        (460, haut + bas, "Les deux réunies", "le peigne, dès que cela bouge"),
    ):
        o.append(groupe(contenu + cadre, x, 64))
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
    return "".join(o)


def bob(colonne, connues):
    """Complète une colonne de pixels dont on ne connaît que les lignes `connues`
    (0 : paires, 1 : impaires), par la spline de Catmull-Rom, comme le bob."""
    h = len(colonne)

    def lit(k):
        k = max(connues, min(h - 1 - (h - 1 - connues) % 2, k))
        return colonne[k]

    return [colonne[k] if k % 2 == connues else (-lit(k - 3) + 9 * lit(k - 1) + 9 * lit(k + 1) - lit(k + 3)) / 16 for k in range(h)]


@schema(
    680, 268, "Un trait d'une ligne clignote",
    "Un trait d'une seule ligne appartient à la trame du haut. Complétée seule, cette trame montre le trait ; la trame du "
    "bas, complétée seule, ne le montre pas. À l'écran, le trait apparaît et disparaît.",
    ".un,.deux{animation:alterne 2.4s steps(1) infinite} .deux{animation-delay:-1.2s;opacity:0}\n"
    "@keyframes alterne{0%{opacity:1}50%{opacity:0}}\n",
)
def scintillement():
    lignes, pas, l = 11, 14, 130
    scene = [205] * lignes
    scene[4] = 40
    haut, bas = bob(scene, 0), bob(scene, 1)

    def bande(valeurs, connues=None):
        o = "".join(rect(0, k * pas, l, pas, gris(v)) for k, v in enumerate(valeurs))
        if connues is not None:
            couleur = (BLEU, ORANGE)[connues]
            o += "".join(rect(-9, k * pas + 2, 5, pas - 4, couleur) for k in range(lignes) if k % 2 == connues)
        return o + rect(0, 0, l, lignes * pas, "none", stroke=FILET)

    o = []
    for x, contenu, titre, sous in (
        (22, bande(scene), "La scène", "un trait d'une ligne"),
        (190, bande(haut, 0), "Trame du haut", "complétée seule"),
        (358, bande(bas, 1), "Trame du bas", "complétée seule"),
        (526, groupe(bande(haut), id="h", **{"class": "un"}) + groupe(bande(bas), **{"class": "deux"}), "À l'écran", "tour à tour (ralenti)"),
    ):
        o.append(groupe(contenu, x, 64) + texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
    o.append(texte(22, 244, "Les repères de couleur marquent les lignes que la caméra a relevées ; les autres sont calculées.", classe="petit"))
    return "".join(o)


@schema(
    680, 286, "L'idée de QTGMC",
    "La ligne qui manque à l'image présente a été relevée un instant plus tôt par l'autre trame. L'objet a bougé depuis : il "
    "faut la reprendre là où elle était.",
)
def idee():
    lignes, pas, l = 12, 14, 250
    h = lignes * pas

    def trame(couleur, fond, impair, decalage):
        o = []
        for k in range(lignes):
            if k % 2 == impair:
                o.append(rect(0, k * pas, l, pas - 1, fond))
                if 2 <= k <= 9:
                    o.append(rect(decalage, k * pas, 90, pas - 1, couleur))
            else:
                o.append(rect(0.5, k * pas + 0.5, l - 1, pas - 2, FOND, stroke="#e6e3dc", stroke_dasharray="3 4"))
        return "".join(o)

    avant = trame(ORANGE, "#fdeee6", 1, 40)
    present = trame(BLEU, "#e8f1fc", 0, 110)
    k = 5
    vise = rect(110, k * pas - 1, 90, pas + 1, "none", stroke=ENCRE, stroke_width=2)
    source = rect(40, k * pas - 1, 90, pas + 1, "none", stroke=ENCRE, stroke_width=2)
    o = [
        texte(24, 32, "Un instant plus tôt", classe="fort") + texte(24, 51, "l'autre trame", classe="petit"),
        texte(406, 32, "Maintenant", classe="fort") + texte(406, 51, "la trame présente", classe="petit"),
        groupe(avant + source, 24, 64), groupe(present + vise, 406, 64),
        chemin(f"M{24 + 132} {64 + k * pas + 7}C300 {64 + k * pas + 7} 330 {64 + k * pas + 7} {406 + 106} {64 + k * pas + 7}", ENCRE, 2, fleche=True),
        texte(24, 258, "Cette ligne, la caméra l'a vue.", classe="petit"),
        texte(406, 258, "Elle manque ici : on la reprend, à sa place d'alors.", classe="petit"),
    ]
    return "".join(o)


@schema(
    680, 250, "La moyenne dans le temps éteint le clignotement",
    "Le contraste d'un trait d'une ligne dans huit images successives : complété seul, il vaut 100 puis 0 ; moyenné, 50 "
    "partout ; ravivé et borné, 75 partout.",
)
def moyenne():
    seul = [100, 0] * 4
    poids = (1, 4, 6, 4, 1)
    moy = [sum(p * seul[(i + d) % 2] for d, p in zip(range(-2, 3), poids)) / 16 for i in range(8)]
    o = []
    for x, valeurs, couleur, titre, sous in (
        (28, seul, ORANGE, "Chaque trame seule", "100, puis 0 : le trait clignote"),
        (244, moy, BLEU, "Moyenne de cinq images", f"{n(moy[0])} partout : stable, mais pâle"),
        (460, [75] * 8, VERT, "Ravivée, puis bornée", "75 partout"),
    ):
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        o.append(barres(x, 204, 188, 124, valeurs, 100, couleur))
        o.append(texte(x, 224, "image 1", classe="petit") + texte(x + 188, 224, "image 8", "end", "petit"))
    return "".join(o)


@schema(
    680, 342, "Les quatre lettres de TGMC, dans l'ordre où elles travaillent",
    "Cinq images qui se suivent, où un objet avance : T, le temps. Dans chacune, une flèche va de l'objet à la place qu'il "
    "occupe dans l'image du milieu : M, le mouvement. Chaque objet est ramené à cette place : C, la compensation. Les cinq "
    "images se mélangent enfin selon les poids 1, 4, 6, 4 et 1, qui dessinent une cloche : G, de Gauss.",
)
def quatre_lettres():
    x0, l, h, pas = 232, 78, 44, 88
    temps, mouvement, compensation, gauss = 34, 108, 182, 260
    o = []
    for y, lettre, nom, sous in (
        (temps, "T", "le temps", "cinq images qui se suivent"), (mouvement, "M", "le mouvement", "de combien il a bougé"),
        (compensation, "C", "la compensation", "chacun remis à sa place"), (gauss, "G", "la cloche de Gauss", "la voix de chaque image"),
    ):
        o.append(f'<text x="24" y="{y + 34}" style="font-size:34px;font-weight:700">{lettre}</text>')
        o.append(texte(62, y + 19, nom, classe="fort") + texte(62, y + 37, sous, classe="petit"))
    for k, quand in enumerate(("deux avant", "avant", "maintenant", "après", "deux après")):
        x, couleur = x0 + k * pas, BLEU if k == 2 else ORANGE
        ici, la = x + l / 2 + (k - 2) * 15, x + l / 2
        o.append(texte(la, 22, quand, "middle", "petit"))
        o.extend(rect(x, y, l, h, "#f6f5f1", rx=4) for y in (temps, mouvement, compensation))
        o.append(rond(ici, temps + h / 2, 7, couleur) + rond(la, compensation + h / 2, 7, couleur))
        if k == 2:
            o.append(rond(la, mouvement + h / 2, 7, couleur))
        else:
            o.append(rond(la, mouvement + h / 2, 7, "none", stroke=BLEU, stroke_width=1.5, stroke_dasharray="3 2"))
            o.append(rond(ici, mouvement + h / 2, 7, couleur, opacity=0.4) + trait(ici, mouvement + h / 2, la, mouvement + h / 2, ENCRE, 1.2, True))
    poids, base = (1, 4, 6, 4, 1), gauss + 50
    o.append(barres(x0 - (pas - l) / 2, base, 5 * pas, 44, poids, 6, [ORANGE, ORANGE, BLEU, ORANGE, ORANGE], part=0.4))
    o.append(courbe([(x0 + l / 2 + (2 + d / 20) * pas, base - 44 / 6 * gaussienne(d / 20, sum(poids))) for d in range(-48, 49)], ENCRE, 1.5))
    o.extend(texte(x0 + l / 2 + k * pas, base + 18, str(v), "middle", "nombre") for k, v in enumerate(poids))
    return "".join(o)


# ---------------------------------------------------------------- 2. la chaîne


@schema(
    760, 312, "Les deux voies de la chaîne",
    "En haut, la voie qui cherche le mouvement : doubler les lignes, moyenner et flouter, chercher. En bas, la voie qui "
    "fabrique l'image : compléter par NNEDI3, moyenner le long du mouvement, raviver, borner, apaiser. Les vecteurs trouvés "
    "en haut servent en bas.",
)
def chaine():
    def boite(x, y, l, lignes, couleur, fond):
        o = rect(x, y, l, 50, fond, stroke=couleur, stroke_width=1.5, rx=6)
        for i, ligne in enumerate(lignes):
            o += texte(x + l / 2, y + (30 if len(lignes) == 1 else 22 + 17 * i), ligne, "middle")
        return o

    haut, bas = 66, 216
    o = [texte(140, 40, "Pour trouver le mouvement", classe="fort") + texte(340, 40, "ces images ne se verront jamais", classe="petit")]
    o.append(texte(140, 290, "Pour fabriquer l'image", classe="fort") + texte(306, 290, "chaque retouche se verra", classe="petit"))
    cases_haut = [(140, 120, ["doubler", "les lignes"]), (300, 130, ["moyenner,", "réparer, flouter"]), (470, 130, ["chercher", "le mouvement"])]
    cases_bas = [(140, 96, ["compléter", "(NNEDI3)"]), (258, 110, ["moyenner le", "long du mouv."]), (390, 76, ["raviver"]),
                 (488, 76, ["borner"]), (586, 76, ["apaiser"])]
    for cases, y, couleur, fond in ((cases_haut, haut, ORANGE, "#fff6f1"), (cases_bas, bas, BLEU, "#f1f7fe")):
        for (x, l, lignes), suivante in zip(cases, cases[1:] + [None]):
            o.append(boite(x, y, l, lignes, couleur, fond))
            if suivante:
                o.append(trait(x + l + 2, y + 25, suivante[0] - 3, y + 25, GRIS, 1.5, True))
    o.append(rect(20, 124, 84, 50, "#f6f5f1", stroke=GRIS, stroke_width=1.5, rx=6) + texte(62, 146, "trames", "middle") + texte(62, 163, "25 × 2 /s", "middle", "petit"))
    o.append(chemin(f"M104 140H118Q122 140 122 136V{haut + 29}Q122 {haut + 25} 126 {haut + 25}H137", GRIS, 1.5, fleche=True))
    o.append(chemin(f"M104 158H118Q122 158 122 162V{bas + 21}Q122 {bas + 25} 126 {bas + 25}H137", GRIS, 1.5, fleche=True))
    o.append(trait(664, bas + 25, 690, bas + 25, GRIS, 1.5, True) + texte(694, bas + 23, "50", classe="fort") + texte(694, bas + 38, "images/s", classe="petit"))
    # Les vecteurs descendent vers la moyenne, les bornes et l'apaisement.
    o.append(chemin(f"M535 {haut + 52}V150H313V{bas - 3}", ORANGE, 2, fleche=True))
    o.append(chemin(f"M535 150H526V{bas - 3}", ORANGE, 2, fleche=True) + chemin(f"M535 150H624V{bas - 3}", ORANGE, 2, fleche=True))
    o.append(texte(330, 143, "vecteurs : d'où vient chaque carré", classe="petit"))
    return "".join(o)


# ---------------------------------------------------------------- 3. les notions


@schema(
    680, 268, "Une image est un tableau de nombres",
    "À gauche, un morceau d'image agrandi : un trait clair sur fond sombre. À droite, le même morceau, avec le nombre que "
    "porte chaque pixel, de 0 pour le noir à 255 pour le blanc.",
)
def pixels_nombres():
    valeurs = [[round(60 + 160 * max(0, 1 - abs(i - j - 1) / 1.7)) for i in range(8)] for j in range(6)]
    return (
        texte(24, 34, "Ce que l'on voit", classe="fort") + texte(384, 34, "Ce que le programme lit", classe="fort")
        + pixels(24, 50, 33, valeurs, nombres=False) + pixels(384, 50, 33, valeurs)
        + trait(306, 149, 366, 149, GRIS, 1.5, True)
    )


@schema(
    680, 262, "Partager la couleur entre pixels voisins",
    "Trois façons de ranger la couleur. En 4:4:4 chaque pixel a la sienne ; en 4:2:2 deux pixels côte à côte partagent la "
    "même ; en 4:2:0 quatre pixels en carré.",
)
def couleur():
    c, o = 42, []
    for x, (l, h), titre, sous in (
        (28, (1, 1), "4:4:4", "une couleur par pixel"),
        (252, (2, 1), "4:2:2, la cassette", "une couleur pour deux pixels"),
        (476, (2, 2), "4:2:0, le DVD", "une couleur pour quatre"),
    ):
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        for j in range(4):
            for i in range(4):
                o.append(rect(x + i * c, 64 + j * c, c - 1, c - 1, gris(225 - 14 * ((i * 3 + j * 5) % 4))))
        for j in range(0, 4, h):
            for i in range(0, 4, l):
                o.append(rect(x + i * c + 4, 64 + j * c + 4, l * c - 9, h * c - 9, "none", stroke=ORANGE, stroke_width=1.5, rx=8))
                o.append(rond(x + (i + l / 2) * c - 0.5, 64 + (j + h / 2) * c - 0.5, 5, ORANGE))
    return "".join(o)


@schema(
    680, 250, "Un flou est une moyenne pesée",
    "Une rangée de pixels vaut 10, sauf un, qui vaut 90. Chaque pixel du résultat est la moyenne de trois voisins, celui du "
    "milieu comptant double : le pic de 90 devient 30, 50, 30.",
)
def flou():
    avant = [10, 10, 10, 90, 10, 10, 10]
    apres = [round((avant[max(i - 1, 0)] + 2 * avant[i] + avant[min(i + 1, 6)]) / 4) for i in range(7)]
    c, x = 46, 24
    o = [texte(x, 32, "Avant", classe="fort"), pixels(x, 44, c, [avant]), texte(x, 236, "Après", classe="fort"), pixels(x, 168, c, [apres])]
    cible = x + 3.5 * c
    for i, poids in ((2, "× 1"), (3, "× 2"), (4, "× 1")):
        depart = x + (i + 0.5) * c
        o.append(trait(depart, 92, cible + (i - 3) * 8, 164, GRIS, 1.5, True))
        o.append(texte(depart + (i - 3) * -4 + (8 if i >= 3 else -8), 126, poids, "start" if i >= 3 else "end", "petit"))
    o.append(texte(390, 110, "Le pixel du milieu :", classe="petit"))
    o.append(texte(390, 134, f"(10 + 2 × 90 + 10) / 4 = {apres[3]}", classe="fort"))
    o.append(texte(390, 160, "Le pic s'étale et s'abaisse ;", classe="petit") + texte(390, 177, "le total, lui, ne change pas.", classe="petit"))
    return "".join(o)


@schema(
    680, 272, "Des moyennes de deux, répétées, dessinent la cloche de Gauss",
    "À gauche, le début du triangle de Pascal : 1 1, puis 1 2 1, 1 3 3 1 et 1 4 6 4 1, où chaque nombre est la somme des deux "
    "qui le surmontent. À droite, la dernière ligne en barres, et la courbe de Gauss qui la suit de près.",
)
def cloche():
    o = [texte(24, 32, "Des moyennes de deux, répétées", classe="fort") + texte(24, 51, "chaque nombre est la somme des deux du dessus", classe="petit")]
    lignes = [[1, 1]]
    while len(lignes) < 4:
        lignes.append([a + b for a, b in zip([0] + lignes[-1], lignes[-1] + [0])])
    cases = []
    for j, ligne in enumerate(lignes):
        y, derniere = 84 + j * 46, j == len(lignes) - 1
        for i, v in enumerate(ligne):
            x = 160 + (i - (len(ligne) - 1) / 2) * 52
            if not derniere:
                o.extend(trait(x, y, x + cote * 26, y + 46, GRIS, 1) for cote in (-1, 1))
            cases.append(rect(x - 17, y - 13, 34, 26, "#f1f7fe" if derniere else "#f6f5f1", stroke=BLEU if derniere else FILET, rx=6))
            cases.append(texte(x, y + 5, str(v), "middle", "nombre"))
    o += cases
    poids, base, pas = lignes[-1], 214, 40
    o.append(texte(380, 32, "Les poids de QTGMC", classe="fort") + texte(380, 51, "en trait, la cloche de Gauss", classe="petit"))
    o.append(barres(418, base, 5 * pas, 130, poids, 6, BLEU))
    o.extend(texte(438 + i * pas, base + 18, str(v), "middle", "nombre") for i, v in enumerate(poids))
    o.append(courbe([(518 + d / 20 * pas, base - 130 / 6 * gaussienne(d / 20, sum(poids))) for d in range(-66, 67)], ENCRE, 1.5))
    o.append(texte(438, base + 38, "deux avant", "middle", "petit") + texte(518, base + 38, "maintenant", "middle", "petit") + texte(598, base + 38, "deux après", "middle", "petit"))
    return "".join(o)


@schema(
    680, 250, "Le minimum, puis le maximum",
    "Un profil porte un pic étroit et un plateau large. Prendre le minimum de trois voisins efface le pic et rogne le "
    "plateau ; prendre ensuite le maximum rend au plateau sa largeur, mais le pic ne revient pas.",
)
def minimum_maximum():
    v = [20] * 3 + [90] + [20] * 3 + [90] * 4 + [20] * 3
    k = len(v)
    mini = [min(v[max(i - 1, 0): i + 2]) for i in range(k)]
    maxi = [max(mini[max(i - 1, 0): i + 2]) for i in range(k)]
    o = []
    for x, valeurs, titre, sous in (
        (24, v, "Au départ", "un pic étroit, un plateau large"),
        (244, mini, "Le minimum de trois voisins", "le pic disparaît"),
        (464, maxi, "puis leur maximum", "le plateau revient, pas le pic"),
    ):
        couleurs = [ORANGE if i == 3 and valeurs is v else BLEU for i in range(k)]
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        o.append(barres(x, 214, 192, 130, valeurs, 90, couleurs, part=0.7))
    return "".join(o)


# ---------------------------------------------------------------- 4. chaque étape


@schema(
    680, 250, "À parts égales, le clignotement s'inverse ; avec les poids 1, 2, 1, il s'éteint",
    "Le contraste d'un trait d'une ligne dans huit images successives. Seul, il vaut 100 puis 0. La moyenne de trois images à "
    "parts égales donne 33 puis 67 : le trait clignote à contretemps. Avec les poids 1, 2, 1, elle donne 50 partout.",
)
def contretemps():
    seul = [100, 0] * 4

    def moyennes(poids):
        return [sum(p * seul[(i + d) % 2] for d, p in zip((-1, 0, 1), poids)) / sum(poids) for i in range(8)]

    plates, pesees = moyennes((1, 1, 1)), moyennes((1, 2, 1))
    o = []
    for x, valeurs, couleur, titre, sous in (
        (28, seul, ORANGE, "Le trait, image par image", "100, puis 0 : il clignote"),
        (244, plates, GRIS, "Trois images à parts égales", f"{plates[0]:.0f}, puis {plates[1]:.0f} : à contretemps"),
        (460, pesees, BLEU, "Avec les poids 1, 2, 1", f"{n(pesees[0])} partout : il ne clignote plus"),
    ):
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        o.append(barres(x, 204, 188, 124, valeurs, 100, couleur))
        o.append(texte(x, 224, "image 1", classe="petit") + texte(x + 188, 224, "image 8", "end", "petit"))
    return "".join(o)


@schema(
    680, 286, "Deviner une ligne d'après quatre",
    "Quatre lignes connues valent 100, 120, 160 et 170. Une courbe lisse passe par ces quatre points ; à mi-chemin des deux "
    "du milieu, elle donne la valeur de la ligne manquante.",
)
def interpolation():
    p = [100, 120, 160, 170]
    resultat = (-p[0] + 9 * p[1] + 9 * p[2] - p[3]) / 16
    colonne = [[p[0]], [None], [p[1]], [None], [p[2]], [None], [p[3]]]
    o = [texte(24, 32, "Une colonne de l'image", classe="fort"), pixels(24, 46, 32, colonne)]
    o.append(rect(24, 46 + 3 * 32, 32, 32, "none", stroke=VERT, stroke_width=2.5, rx=3))
    for j, poids in ((0, "× -1"), (2, "× 9"), (4, "× 9"), (6, "× -1")):
        o.append(texte(66, 46 + j * 32 + 21, poids, classe="petit"))
    o.append(texte(118, 150, f"(-100 + 9 × 120 + 9 × 160 - 170) / 16 = {virgule(resultat)}", classe="fort"))
    o.append(texte(118, 172, f"arrondi à {round(resultat)}", classe="petit"))
    # La courbe de Catmull-Rom entre les deux points du milieu, et ses voisines.
    gx, gy, gl, gh = 440, 232, 210, 170

    def pose(t, v):
        return gx + gl * t / 3, gy - gh * (v - 90) / 90

    def spline(a, b, c, d, t):
        return 0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t * t + (3 * b - 3 * c + d - a) * t**3)

    q = [2 * p[0] - p[1]] + p + [2 * p[3] - p[2]]
    o.append(courbe([pose(i + k / 12, spline(*q[i: i + 4], k / 12)) for i in range(3) for k in range(13)], BLEU))
    for i, v in enumerate(p):
        x, y = pose(i, v)
        o.append(rond(x, y, 5, BLEU, stroke=FOND, stroke_width=2) + texte(x + (-9 if i > 1 else 9), y + (-9 if i > 1 else 18), str(v), "end" if i > 1 else "start", "petit nombre"))
    x, y = pose(1.5, resultat)
    o.append(rond(x, y, 7, VERT, stroke=FOND, stroke_width=2) + texte(x + 12, y + 5, str(round(resultat)), classe="fort"))
    o.append(trait(gx - 14, gy, gx + gl + 10, gy, FILET, 1) + texte(gx, gy + 22, "ligne du dessus", classe="petit") + texte(gx + gl, gy + 22, "du dessous", "end", "petit"))
    return "".join(o)


@schema(
    680, 326, "Trier les changements d'après leur hauteur",
    "Deux colonnes de pixels montrent ce que la moyenne a changé. Un changement haut d'une ligne disparaît quand on prend le "
    "plus petit de cinq voisins, et le plus grand de cinq ne le ramène pas ; un changement haut de sept lignes revient entier.",
)
def reparation():
    def glisse(v, f):
        return [f(v[max(i - 2, 0): i + 3]) for i in range(len(v))]

    o, c = [], 15
    for x, hauteur, titre, sous, verdict in (
        (24, 1, "Un trait qui clignote", "le changement a une ligne de haut", "Rien ne reste : on garde la moyenne."),
        (364, 7, "Une personne qui passe", "le changement a sept lignes de haut", "Tout revient : on rend l'image d'avant."),
    ):
        ecart = [1 if abs(i - 6) <= hauteur // 2 else 0 for i in range(13)]
        mini = glisse(ecart, min)
        maxi = glisse(mini, max)
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        for k, (colonne, nom) in enumerate(((ecart, "le changement"), (mini, "plus petit de 5"), (maxi, "plus grand de 5"))):
            cx = x + 20 + k * 104
            o += [rect(cx, 64 + j * c, 44, c - 1.5, ORANGE if v else "#f1efe9") for j, v in enumerate(colonne)]
            o.append(texte(cx + 22, 64 + 13 * c + 16, nom, "middle", "petit"))
            if k:
                o.append(trait(cx - 52, 64 + 6.5 * c, cx - 10, 64 + 6.5 * c, GRIS, 1.5, True))
        o.append(texte(x, 308, verdict))
    return "".join(o)


@schema(
    680, 254, "Mesurer la ressemblance de deux carrés",
    "Deux carrés de quatre pixels de côté, l'un de l'image présente, l'autre de l'image voisine. On fait la différence "
    "pixel par pixel, sans signe, et l'on additionne : plus la somme est petite, plus les carrés se ressemblent.",
)
def ressemblance():
    a = [[62, 64, 120, 180], [60, 90, 175, 190], [66, 140, 188, 192], [110, 182, 190, 194]]
    ecarts = [[1, -2, 4, 0], [2, -5, 1, 3], [0, 6, -2, 1], [-3, 2, 0, -1]]
    b = [[v + e for v, e in zip(x, y)] for x, y in zip(a, ecarts)]
    d = [[abs(e) for e in y] for y in ecarts]
    somme = sum(map(sum, d))
    c = 40
    o = []
    for x, tableau, titre, signe in ((24, a, "Ici", "-"), (224, b, "Là-bas", "="), (424, None, "L'écart, sans signe", "")):
        o.append(texte(x, 32, titre, classe="fort"))
        if tableau:
            o.append(pixels(x, 46, c, tableau))
            o.append(texte(x + 180, 134, signe, "middle", "fort"))
        else:
            for j in range(4):
                for i in range(4):
                    o.append(rect(x + i * c + 1, 46 + j * c + 1, c - 2, c - 2, "#eaf2fd") + texte(x + (i + 0.5) * c, 46 + (j + 0.5) * c + 5, str(d[j][i]), "middle", "nombre"))
    o.append(texte(600, 122, "somme", classe="petit") + texte(600, 146, str(somme), classe="fort"))
    o.append(texte(24, 234, "Zéro voudrait dire : les mêmes pixels, exactement.", classe="petit"))
    return "".join(o)


def cherche(cout, depart):
    """La recherche en hexagone puis en carré, comme MVTools : les étapes, chacune
    avec son centre, les points essayés et le meilleur."""
    hexagone = [(-2, 0), (-1, 2), (1, 2), (2, 0), (1, -2), (-1, -2)]
    carre = [(i, j) for j in (-1, 0, 1) for i in (-1, 0, 1) if (i, j) != (0, 0)]
    etapes, centre = [], depart
    while True:
        essais = [(centre[0] + i, centre[1] + j) for i, j in hexagone]
        meilleur = min(essais + [centre], key=lambda p: cout(*p))
        etapes.append((centre, essais, meilleur))
        if meilleur == centre:
            break
        centre = meilleur
    essais = [(centre[0] + i, centre[1] + j) for i, j in carre]
    etapes.append((centre, essais, min(essais + [centre], key=lambda p: cout(*p))))
    return etapes


@schema(
    680, 344, "Chercher de proche en proche",
    "Une carte des déplacements possibles, d'autant plus sombre que le carré ressemble. La recherche part d'une première "
    "idée, essaie six points en hexagone, va au meilleur, recommence, puis finit par les huit points voisins.",
    "".join(f".e{i}{{animation:e{i} 9s linear infinite}}\n@keyframes e{i}{{0%,{8 + 18 * i}%{{opacity:0}}{10 + 18 * i}%,97%{{opacity:1}}100%{{opacity:0}}}}\n" for i in range(4)),
)
def recherche():
    c, x0, y0 = 28, 24, 24

    def cout(x, y):
        return 90 + 55 * (x - 5.2) ** 2 * 0.55 + 55 * (y + 3.1) ** 2 * 0.8 + 6 * math.sin(3 * x + 2 * y)

    xs, ys = range(-3, 9), range(-6, 4)
    haut = max(cout(x, y) for x in xs for y in ys)

    def place(x, y):
        return x0 + (x - xs[0] + 0.5) * c, y0 + (y - ys[0] + 0.5) * c

    o = []
    for y in ys:
        for x in xs:
            px, py = place(x, y)
            f = (cout(x, y) / haut) ** 0.45
            teinte = [round(a + (b - a) * f) for a, b in ((37, 240), (90, 246), (150, 252))]
            o.append(rect(px - c / 2 + 0.5, py - c / 2 + 0.5, c - 1, c - 1, "#" + "".join(f"{t:02x}" for t in teinte)))
    etapes = cherche(cout, (0, 0))
    for i, (centre, essais, meilleur) in enumerate(etapes):
        g = [trait(*place(*centre), *place(*meilleur), ENCRE, 2.5, True) if meilleur != centre else ""]
        g += [rond(*place(*p), 6, FOND, stroke=ORANGE, stroke_width=2.5) for p in essais]
        g.append(rond(*place(*centre), 6, ORANGE, stroke=FOND, stroke_width=2))
        o.append(groupe("".join(g), **{"class": f"e{min(i, 3)}"}))
    px, py = place(*etapes[-1][2])
    o.append(groupe(rect(px - c / 2, py - c / 2, c, c, "none", stroke=VERT, stroke_width=3.5), **{"class": "e3"}))
    x = 384
    for y, titre, sous in (
        (48, "1. Partir d'une bonne idée", "le mouvement des carrés voisins"),
        (112, "2. Essayer six points autour", "et marcher vers le meilleur"),
        (176, "3. Recommencer", "tant que le centre n'est pas le meilleur"),
        (240, "4. Finir par les huit voisins", "le cadre vert est la réponse"),
    ):
        o.append(texte(x, y, titre, classe="fort") + texte(x, y + 19, sous, classe="petit"))
    o.append(texte(24, 326, "Chaque case est un déplacement possible ; plus elle est sombre, mieux le carré ressemble.", classe="petit"))
    vus = len({p for e in etapes for p in e[1]} | {e[0] for e in etapes})
    o.append(texte(x, 292, f"{vus} essais, au lieu de {len(xs) * len(ys)}.", classe="petit"))
    return "".join(o)


@schema(
    680, 250, "Chercher d'abord dans une petite image",
    "La même scène à quatre tailles, chacune moitié de la précédente. Un grand déplacement dans l'image entière n'est plus "
    "qu'un petit pas dans la plus petite ; la réponse, doublée d'étage en étage, sert de point de départ au suivant.",
)
def pyramide():
    o, x = [], 24
    for i in range(4):
        l, h = 240 / 2**i, 160 / 2**i
        y = 206 - h
        o.append(rect(x, y, l, h, "#f1f7fe", stroke=FILET))
        ax, ay, bx, by = x + l * 0.22, y + h * 0.66, x + l * 0.68, y + h * 0.34
        r = 19 / 2**i + 1
        o.append(rond(ax, ay, r, ORANGE, opacity=0.55) + rond(bx, by, r, BLEU))
        o.append(trait(ax, ay, bx, by, ENCRE, 2 if i < 2 else 1.5, i < 3))
        pas = round(math.hypot((bx - ax), (by - ay)))
        o.append(texte(x + l / 2, 226, f"{pas} pixels" if i < 3 else f"{pas}", "middle", "petit nombre"))
        x += l + 34
    o.append(texte(24, 32, "Image entière", classe="fort") + texte(298, 32, "puis moitié, quart, huitième...", classe="fort"))
    o.append(texte(676 - 20, 118, "On commence ici,", "end", "petit") + texte(676 - 20, 135, "où le pas est court,", "end", "petit") + texte(676 - 20, 152, "et l'on remonte.", "end", "petit"))
    return "".join(o)


@schema(
    680, 214, "Regarder entre deux pixels",
    "Pour connaître l'image à mi-chemin de deux pixels, on pèse les six pixels voisins par 1, -5, 20, 20, -5 et 1, et l'on "
    "divise par 32.",
)
def demi_pixel():
    v, poids = [10, 10, 90, 90, 10, 10], [1, -5, 20, 20, -5, 1]
    resultat = sum(a * b for a, b in zip(v, poids)) / 32
    c, x = 54, 24
    o = [texte(x, 32, "Six pixels voisins, et le point qu'on cherche entre les deux du milieu", classe="fort"), pixels(x, 48, c, [v])]
    for i, p in enumerate(poids):
        o.append(texte(x + (i + 0.5) * c, 122, f"× {p}", "middle", "petit nombre"))
    o.append(trait(x + 3 * c, 40, x + 3 * c, 132, VERT, 2.5) + rond(x + 3 * c, 48 + c / 2, 7, VERT, stroke=FOND, stroke_width=2))
    o.append(texte(x, 164, f"(10 - 50 + 1800 + 1800 - 50 + 10) / 32 = {virgule(resultat)}", classe="fort nombre"))
    o.append(texte(x, 188, "La moyenne des deux pixels du milieu dirait 90, et raboterait la crête.", classe="petit"))
    return "".join(o)


@schema(
    680, 290, "NNEDI3 : deviner un pixel d'après ses voisins",
    "Le pixel manquant est entouré d'une fenêtre de seize colonnes sur six lignes connues. Trente-deux neurones regardent "
    "cette fenêtre ; chacun propose une valeur et dit combien il s'y fie ; la réponse est la moyenne de leurs avis.",
)
def reseau():
    c, x, y = 17, 24, 66
    o = [texte(24, 32, "La fenêtre", classe="fort") + texte(24, 51, "16 colonnes, 6 lignes de la trame", classe="petit")]
    for j in range(11):
        connue = j % 2 == 0
        for i in range(16):
            v = 215 if i + j * 0.9 > 12.4 else 90 + 6 * ((i * 7 + j * 3) % 4)
            if connue:
                o.append(rect(x + i * c, y + j * c, c - 1, c - 1, gris(v)))
            elif j == 5 and i == 7:
                o.append(rect(x + i * c - 1, y + j * c - 1, c + 1, c + 1, VERT) + texte(x + (i + 0.5) * c - 0.5, y + (j + 0.5) * c + 4, "?", "middle", "fort"))
    cx = 440
    for k in range(9):
        ny = 74 + k * 22
        o.append(chemin(f"M{x + 16 * c + 6} {y + 5.5 * c}C350 {y + 5.5 * c} 380 {ny} {cx - 11} {ny}", FILET, 1.2))
        o.append(chemin(f"M{cx + 11} {ny}C500 {ny} 530 {y + 5.5 * c} 566 {y + 5.5 * c}", FILET, 1.2))
        o.append(rond(cx, ny, 8, BLEU) if k != 7 else "".join(rond(cx, ny - 5 + 5 * d, 1.6, GRIS) for d in range(3)))
    o.append(texte(400, 32, "32 neurones", classe="fort") + texte(400, 51, "un avis, et son poids", classe="petit"))
    o.append(rect(572, y + 5.5 * c - 15, 30, 30, VERT, rx=3) + texte(568, 32, "Le pixel", classe="fort") + texte(568, 51, "moyenne des avis", classe="petit"))
    o.append(texte(24, 276, "Les lignes blanches sont celles qui manquent ; la fenêtre est centrée sur le pixel à deviner.", classe="petit"))
    return "".join(o)


@schema(
    680, 268, "Moyenner avec ou sans le mouvement",
    "Un objet occupe trois places dans trois images successives. Leur moyenne simple montre trois fantômes pâles ; si l'on "
    "ramène d'abord l'objet à la même place, la moyenne le montre net.",
    ".avant{animation:avant 6s ease-in-out infinite} .apres{animation:apres 6s ease-in-out infinite}\n"
    "@keyframes avant{0%,12%{transform:translateX(-46px)}45%,92%{transform:translateX(0)}}\n"
    "@keyframes apres{0%,12%{transform:translateX(46px)}45%,92%{transform:translateX(0)}}\n",
)
def compensation():
    o = [texte(24, 32, "Trois images successives", classe="fort") + texte(24, 51, "l'objet avance", classe="petit")]
    for k, couleur in enumerate((ORANGE, BLEU, ORANGE)):
        o.append(rect(24, 64 + k * 62, 190, 54, "#f6f5f1", rx=4) + rond(131 + (k - 1) * 46, 91 + k * 62, 20, couleur))
        o.append(texte(32, 80 + k * 62, ("avant", "ici", "après")[k], classe="petit"))
    for x, titre, sous, classes in (
        (246, "Moyenne simple", "trois fantômes", ("", "", "")),
        (462, "Moyenne compensée", "chaque image ramenée à sa place", ("avant", "", "apres")),
    ):
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        o.append(rect(x, 64, 194, 178, "#f6f5f1", rx=4))
        for k, classe in enumerate(classes):
            decale = (k - 1) * 46 if titre == "Moyenne simple" else 0
            o.append(rond(x + 97 + decale, 153, 34, VERT, opacity=0.42, **({"class": classe} if classe else {})))
    return "".join(o)


@schema(
    680, 262, "Des carrés qui se recouvrent",
    "Chaque carré s'éteint doucement vers ses bords pendant que son voisin s'allume. En tout point la somme des poids vaut "
    "un : aucune couture ne se voit.",
)
def recouvrement():
    x0, y0, l, h, pas = 40, 206, 610, 130, 122

    def fenetre(u):
        """Poids d'un carré de largeur 2, centré en 1, qui recouvre ses voisins de moitié."""
        return math.sin(math.pi * u / 2) ** 2 if 0 <= u <= 2 else 0.0

    o = [texte(24, 32, "Le poids de chaque carré, le long d'une ligne", classe="fort")]
    for k in range(-1, 5):
        points = []
        for i in range(0, 41):
            u = i / 20
            x = x0 + (k + u) * pas
            if x0 - 0.1 <= x <= x0 + l + 0.1:
                points.append((x, y0 - h * fenetre(u)))
        if len(points) > 1:
            o.append(courbe(points, (BLEU, ORANGE)[k % 2]))
    o.append(trait(x0, y0 - h, x0 + l, y0 - h, VERT, 2.5) + trait(x0, y0, x0 + l, y0, FILET, 1))
    o.append(texte(x0 + l, y0 - h - 10, "leur somme : toujours 1", "end", "petit"))
    o.append(texte(x0 - 8, y0 - h + 4, "1", "end", "petit nombre") + texte(x0 - 8, y0 + 4, "0", "end", "petit nombre"))
    o.append(texte(x0, 236, "8 pixels séparent deux carrés voisins, larges de 16.", classe="petit"))
    return "".join(o)


@schema(
    680, 280, "La confiance selon la ressemblance",
    "Le poids d'un carré voisin baisse à mesure que l'écart grandit : 1 pour un écart nul, 0,6 pour la moitié du seuil, 0 au "
    "seuil et au-delà.",
)
def confiance():
    x0, y0, l, h, seuil = 64, 222, 560, 150, 640

    def poids(d):
        return max(0.0, (seuil**2 - d**2) / (seuil**2 + d**2))

    def pose(d):
        return x0 + l * d / 800, y0 - h * poids(d)

    o = [texte(24, 32, "Ce que pèse un carré voisin dans la moyenne", classe="fort")]
    o.append(trait(x0, y0, x0 + l, y0, FILET, 1) + trait(x0, y0 - h, x0 + l, y0 - h, FILET, 1))
    o.append(texte(x0 - 8, y0 - h + 4, "1", "end", "petit nombre") + texte(x0 - 8, y0 + 4, "0", "end", "petit nombre"))
    o.append(courbe([pose(d) for d in range(0, 801, 10)], BLEU))
    for d, mot, dx, dy, ancre in ((0, "identique : poids entier", 10, -10, "start"), (seuil / 2, f"moitié du seuil : {virgule(poids(seuil / 2))}", 12, -4, "start"),
                                  (seuil, "au seuil : plus rien", 10, -12, "start")):
        x, y = pose(d)
        o.append(rond(x, y, 5.5, BLEU, stroke=FOND, stroke_width=2) + texte(x + dx, y + dy, mot, ancre))
    for d in (0, 320, 640):
        o.append(texte(pose(d)[0], y0 + 20, str(d), "middle", "petit nombre"))
    o.append(texte(x0 + l, y0 + 20, "écart", "end", "petit") + texte(x0, y0 + 42, "Seuil 640, celui de la première moyenne (ThSAD1).", classe="petit"))
    return "".join(o)


@schema(
    680, 262, "Raviver, puis retenir",
    "Le profil d'un contour. La moyenne l'a adouci ; le réaffûtage le redresse mais déborde de part et d'autre ; les bornes "
    "coupent ce qui dépasse.",
)
def raviver():
    net = [60] * 6 + [180] * 6

    def lisse(v):
        return [(v[max(i - 1, 0)] + 2 * v[i] + v[min(i + 1, len(v) - 1)]) / 4 for i in range(len(v))]

    x = lisse(net)
    vif = [a + 1.5 * (a - b) for a, b in zip(x, lisse(x))]
    borne = [min(180, max(60, v)) for v in vif]
    o = []
    for px, valeurs, couleur, titre, sous in (
        (28, x, BLEU, "Après la moyenne", "le contour est mou"),
        (248, vif, ORANGE, "Ravivé", "plus raide, mais il déborde"),
        (468, borne, VERT, "Borné", "raide, et sans liseré"),
    ):
        def pose(i, v, px=px):
            return px + 184 * i / 11, 222 - 140 * (v - 40) / 160

        o.append(texte(px, 32, titre, classe="fort") + texte(px, 51, sous, classe="petit"))
        for limite in (60, 180):
            o.append(trait(*pose(0, limite), *pose(11, limite), GRIS, 1, stroke_dasharray="4 4"))
        o.append(courbe([pose(i, v) for i, v in enumerate(valeurs)], couleur, 2.5))
        o.append("".join(rond(*pose(i, v), 3.5, couleur, stroke=FOND, stroke_width=1) for i, v in enumerate(valeurs)))
    o.append(texte(28, 246, "En pointillé, la plus petite et la plus grande valeur que la caméra ait vues là.", classe="petit"))
    return "".join(o)


# ---------------------------------------------------------------- 5. les réglages


def spectre(v):
    """La transformée de Fourier, telle qu'on l'écrit au tableau : n x n produits."""
    k = len(v)
    return [sum(x * complex(math.cos(2 * math.pi * f * i / k), -math.sin(2 * math.pi * f * i / k)) for i, x in enumerate(v)) / k for f in range(k)]


def rebours(s):
    k = len(s)
    return [sum((c * complex(math.cos(2 * math.pi * f * i / k), math.sin(2 * math.pi * f * i / k))).real for f, c in enumerate(s)) for i in range(k)]


@schema(
    680, 262, "Retirer le bruit onde par onde",
    "À gauche, une courbe tremblée par le bruit. Au milieu, la force de chacune des ondes qui la composent : trois sont fortes, "
    "les autres, faibles, viennent du bruit. À droite, la courbe refaite sans les plus faibles, presque lisse.",
)
def ondes():
    k = 64
    pur = [math.sin(2 * math.pi * 2 * i / k) + 0.6 * math.sin(2 * math.pi * 5 * i / k + 1) + 0.35 * math.cos(2 * math.pi * 9 * i / k) for i in range(k)]
    bruit = [((math.sin(i * 12.9898 + 4.1) * 43758.5453) % 1 - 0.5) * 1.1 for i in range(k)]
    v = [a + b for a, b in zip(pur, bruit)]
    s = spectre(v)
    seuil = 0.14
    force = [2 * abs(c) for c in s[1: k // 2]]
    # Le filtre de Wiener : chaque onde garde la part de sa puissance qui dépasse celle du bruit.
    propre = rebours([s[0]] + [c * max(0.0, 1 - (seuil / 2 / abs(c)) ** 2) if abs(c) > 0 else 0 for c in s[1:]])
    o = []
    for x, titre, sous in ((24, "Une courbe et son bruit", "ce qu'on relève"), (250, "Les ondes qui la composent", "des plus lentes aux plus rapides"), (476, "Sans le bruit", "ce qu'on refait")):
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
    for x, courbe_, couleur in ((24, v, ORANGE), (476, propre, VERT)):
        o.append(courbe([(x + 180 * i / (k - 1), 146 - 34 * y) for i, y in enumerate(courbe_)], couleur, 2))
    o.append(barres(250, 214, 184, 132, force, 1.1, [BLEU if f > 2 * seuil else ORANGE for f in force], part=0.62))
    o.append(trait(250, 214 - 132 * seuil / 1.1, 434, 214 - 132 * seuil / 1.1, GRIS, 1, stroke_dasharray="4 4"))
    o.append(texte(434, 214 - 132 * seuil / 1.1 - 8, "ce que donne le bruit", "end", "petit"))
    o.append(texte(24, 246, "On retire à chaque onde la part qui vient du bruit : les fortes n'en souffrent guère, les faibles disparaissent.", classe="petit"))
    return "".join(o)


@schema(
    680, 262, "Suivre un contour oblique",
    "Deux lignes connues portent le même bord, décalé de six pixels. Relier chaque pixel à celui d'en face, tout droit, donne au "
    "milieu une bande grise ; relier en oblique donne un bord net, à mi-chemin.",
)
def contour():
    c, k, pente = 22, 14, 3
    haut = [70 if i < 10 else 225 for i in range(k)]
    bas = [70 if i < 4 else 225 for i in range(k)]
    o = []
    for x, d, titre, sous in ((24, 0, "Tout droit", "le bord devient une bande grise"), (356, pente, "Le long du contour", "le bord reste net")):
        milieu = [round((haut[min(i + d, k - 1)] + bas[max(i - d, 0)]) / 2) for i in range(k)]
        o.append(texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
        for y, ligne in ((66, haut), (122, milieu), (178, bas)):
            o += [rect(x + i * c, y, c - 1, 34, gris(v)) for i, v in enumerate(ligne)]
        o.append(rect(x - 2, 120, k * c + 3, 38, "none", stroke=VERT, stroke_width=2.5, rx=3))
        for i in range(3, k - 3, 2):
            o.append(trait(x + (i + d + 0.5) * c, 100, x + (i - d + 0.5) * c, 178, ORANGE, 1.5))
    o.append(texte(24, 240, "En haut et en bas, les lignes que la trame a relevées ; au milieu, dans le cadre, celle qu'on calcule.", classe="petit"))
    return "".join(o)


# ---------------------------------------------------------------- 6. le programme


@schema(
    720, 268, "On ne calcule que ce qu'on demande",
    "Cinq étages en file. La demande de l'image 7 remonte de la sortie vers l'entrée ; les résultats redescendent. Chaque "
    "étage garde ses dernières images, que la demande suivante retrouvera toutes faites.",
    ".demande{transform:translateX(560px);animation:demande 8s linear infinite} .reponse{animation:reponse 8s linear infinite}\n"
    "@keyframes demande{0%{transform:translateX(560px);opacity:1}38%{transform:translateX(0);opacity:1}42%,100%{transform:translateX(0);opacity:0}}\n"
    "@keyframes reponse{0%,42%{transform:translateX(0);opacity:0}46%{transform:translateX(0);opacity:1}88%{transform:translateX(560px);opacity:1}96%,100%{transform:translateX(560px);opacity:0}}\n",
)
def paresse():
    noms = [("lire", "4 à 10"), ("NNEDI3", "4 à 10"), ("moyenner", "6 à 8"), ("raviver", "6 à 8"), ("apaiser", "7")]
    o = []
    for i, (nom, images) in enumerate(noms):
        x = 24 + i * 140
        o.append(rect(x, 96, 112, 56, "#f1f7fe", stroke=BLEU, stroke_width=1.5, rx=6) + texte(x + 56, 130, nom, "middle"))
        o.append(texte(x + 56, 180, "images gardées", "middle", "petit") + texte(x + 56, 198, images, "middle", "nombre"))
        if i < 4:
            o.append(trait(x + 114, 124, x + 137, 124, GRIS, 1.5, True))
    o.append(texte(24, 32, "« Donne-moi l'image 7 »", classe="fort") + texte(220, 32, "la demande part de la sortie et remonte ; l'image redescend", classe="petit"))
    o.append(groupe(rond(80, 74, 9, ORANGE) + texte(80, 78.5, "?", "middle"), **{"class": "demande"}))
    o.append(groupe(rond(80, 74, 9, VERT), **{"class": "reponse"}))
    o.append(texte(24, 240, "Pour l'image 8, presque tout est déjà là : chaque étage n'a qu'une image neuve à faire.", classe="petit"))
    return "".join(o)


@schema(
    720, 250, "Un flux qui ne repasse pas",
    "ffmpeg lit la cassette, qtgmc la désentrelace, ffmpeg l'enregistre : trois programmes reliés par des tubes. qtgmc ne garde "
    "en mémoire qu'une fenêtre d'images autour de celle qu'il calcule.",
    ".fenetre{animation:avance 8s linear infinite}\n@keyframes avance{0%{transform:translateX(0)}100%{transform:translateX(330px)}}\n",
)
def tube():
    o = []
    for x, l, titre, sous in ((24, 160, "ffmpeg", "lit la vidéo"), (280, 160, "qtgmc", "désentrelace"), (536, 160, "ffmpeg", "enregistre")):
        actif = titre == "qtgmc"
        o.append(rect(x, 28, l, 58, "#f1f7fe" if actif else "#f6f5f1", stroke=BLEU if actif else GRIS, stroke_width=1.5, rx=6))
        o.append(texte(x + l / 2, 53, titre, "middle", "fort") + texte(x + l / 2, 72, sous, "middle", "petit"))
    for x in (184, 440):
        o.append(rect(x + 2, 48, 86, 18, "#e6e3dc") + trait(x + 8, 57, x + 86, 57, GRIS, 1.5, True) + texte(x + 46, 40, "tube", "middle", "petit"))
    for i in range(48):
        o.append(rect(24 + i * 14, 140, 12, 34, "#e6e3dc"))
    o.append(groupe(rect(24, 134, 12 * 14 * 2 - 0, 46, BLEU, opacity=0.18, rx=4) + rect(24 + 14 * 11.5, 134, 14, 46, BLEU, rx=2), **{"class": "fenetre"}))
    o.append(texte(24, 122, "La vidéo, image après image", classe="petit"))
    o.append(texte(24, 206, "En bleu pâle, les images gardées en mémoire ; en bleu, celle qu'on calcule.", classe="petit"))
    o.append(texte(24, 226, "La cassette dure des heures ; la fenêtre, elle, ne grandit pas.", classe="petit"))
    return "".join(o)


@schema(
    680, 236, "Un calcul à la fois, ou trente-deux",
    "En haut, une instruction ordinaire traite un pixel, puis le suivant. En bas, une instruction vectorielle en traite "
    "trente-deux d'un coup.",
    "".join(f".u{i}{{animation:un 6.4s steps(1) infinite;animation-delay:{i * 0.2:.1f}s}}\n" for i in range(32))
    + ".tous{animation:tous 6.4s steps(1) infinite}\n@keyframes un{0%{opacity:1}3.2%,100%{opacity:.16}}\n@keyframes tous{0%{opacity:1}3.2%,100%{opacity:.16}}\n",
)
def vectoriel():
    c, x = 19.6, 26
    o = [texte(24, 34, "Un pixel par instruction", classe="fort") + texte(204, 34, "trente-deux instructions", classe="petit")]
    o += [rect(x + i * c, 48, c - 2, 34, ORANGE, **{"class": f"u{i}"}) for i in range(32)]
    o.append(texte(24, 128, "Trente-deux pixels par instruction", classe="fort") + texte(278, 128, "une seule", classe="petit"))
    o.append(groupe("".join(rect(x + i * c, 142, c - 2, 34, BLEU) for i in range(32)), **{"class": "tous"}))
    o.append(texte(24, 212, "Le même travail, dans un registre de 32 octets ; mais tous les pixels doivent subir la même opération.", classe="petit"))
    return "".join(o)


# ---------------------------------------------------------------- les essais


@schema(
    680, 268, "La même erreur : des dents, ou un léger flou",
    "Un trait oblique sur fond clair. Les vecteurs se trompent d'un pixel. À qui garde les lignes relevées et va chercher les "
    "autres à côté, l'erreur donne un trait dentelé, juste une ligne sur deux. À qui moyenne toutes les lignes, elle donne un "
    "trait un peu flou, sans dents.",
)
def dents():
    lignes, colonnes, c = 12, 13, 13

    def scene(glisse):
        """Le trait, noir sur clair, déplacé de `glisse` pixels ; chaque pixel vaut la part que le trait y couvre."""
        def part(x, y):
            milieu = 4.4 + 0.24 * y + glisse
            return max(0, min(x + 1, milieu + 1.3) - max(x, milieu - 1.3))
        return [[215 - 180 * part(x, y) for x in range(colonnes)] for y in range(lignes)]

    vrai, faux = scene(0), scene(1)
    gardees = [vrai[y] if y % 2 == 0 else faux[y] for y in range(lignes)]
    moyennes = [[(a + b) / 2 for a, b in zip(r, s)] for r, s in zip(vrai, faux)]

    def image(valeurs, reperes=False):
        o = "".join(rect(x * c, y * c, c, c, gris(v)) for y, rangee in enumerate(valeurs) for x, v in enumerate(rangee))
        if reperes:
            o += "".join(rect(-9, y * c + 2, 5, c - 4, (BLEU, ORANGE)[y % 2]) for y in range(lignes))
        return o + rect(0, 0, colonnes * c, lignes * c, "none", stroke=FILET)

    o = []
    for x, contenu, titre, sous in (
        (22, image(vrai), "La scène", "un trait fin, de biais"),
        (252, image(gardees, True), "Lignes relevées gardées", "juste, faux, juste, faux : des dents"),
        (482, image(moyennes), "Tout moyenné", "la même erreur : un léger flou"),
    ):
        o.append(groupe(contenu, x, 64) + texte(x, 32, titre, classe="fort") + texte(x, 51, sous, classe="petit"))
    o.append(texte(22, 246, "Dans les deux cas, les vecteurs se trompent d'un pixel. En bleu, les lignes relevées ; en orange, celles qu'on va chercher.", classe="petit"))
    return "".join(o)


def main():
    global LANGUE
    noms = sys.argv[1:] or list(SCHEMAS)
    for LANGUE in ("fr", "en"):
        for nom in noms:
            SCHEMAS[nom]()
    print(f"{len(noms)} schémas dans {os.path.normpath(IMG)}, en français et en anglais")


if __name__ == "__main__":
    main()
