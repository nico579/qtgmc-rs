# Port d'EEDI3m r8 : l'arithmétique à reproduire

L'idée d'EEDI3, un contour qu'on suit en oblique au lieu de l'interpoler tout droit, est expliquée
dans `docs/comprendre.md` (« Suivre les contours »), et le calcul dans `src/eedi3.rs` et ses pages. On
ne trouvera ici que ce qu'il a fallu découvrir pour en rendre les octets.

Le programme de Kevin Stone, dit tritical, a été porté pour VapourSynth par HolyWu : c'est EEDI3m, que
havsfunc appelle. À l'exécution, EEDI3m choisit entre trois écritures du même calcul, en C, en SSE4 et
en AVX2, selon le processeur. Or elles ne rendent pas toutes les mêmes images. Le port suit la version
AVX2, celle de la machine de référence, et la suit sur tout matériel.

## Ce que la version AVX2 fait autrement

**Le coût d'une direction** vaut `fma(alpha, s, fma(reste, v, beta·|u|))`, où `s` mesure ce qui sépare
les voisinages et `v` ce qui sépare le pixel obtenu de ses voisins verticaux. Ce sont deux `mul_add` de
la bibliothèque vectorclass, dans un fichier compilé pour x86-64-v3, qui a l'instruction FMA : deux
arrondis en tout. La version C en fait cinq, un par produit et un par somme.

**Le bord droit** est mal gardé. Pour comparer deux voisinages, EEDI3 en ajoute deux autres, pris aux
points x - u et x + u, quand la même direction y tient encore. Pour le second, la version vectorielle se
trompe de signe : elle demande `x < width + u2` là où il faudrait `x < width - u2`, et le test est
toujours vrai quand u est positif. Près du bord, la somme lit donc plus loin que la marge de douze
pixels qui prolonge la ligne. Ce qu'elle y trouve n'est pas du hasard : les quatre lignes voisines sont
bout à bout dans un même tampon, et c'est le début de la ligne suivante. Le port garde le même tampon
(`Lines`, dans `src/eedi3/path.rs`), et fait ainsi la même faute.

**La vérification** (`vcheck`) mélange le pixel deviné et la valeur sûre par
`(1.0f - a) * d + a * c`, que le compilateur de la référence, GCC, transforme en `fma(1 - a, d, a·c)`.
Sur 8 bits, cela ne change rien : avec les seuils par défaut, les seuls que QTGMC emploie, `a` est un
multiple de 1/64, et tout le calcul est exact. Avec plus de bits, `a` prend des valeurs plus fines, la
somme s'arrondit, et l'instruction compte. Le port la fait donc comme le greffon. Mais il garde `a` en
nombre entier, en soixante-quatrièmes sur 8 bits et en parts plus petites au-delà
(`src/eedi3/check.rs`) ; un essai le confronte à la formule du greffon.

**Deux façons de prolonger l'image** coexistent, et il faut garder les deux. Pour chercher les
directions, la trame se reflète en répétant sa première ligne : au-dessus de la ligne 0 vient la ligne 0,
puis la 1. Pour deviner les pixels, l'image se replie sans la répéter : au-dessus de la ligne 0 vient la
ligne 1. Dans un plan de deux lignes, ce repli tombe sur une ligne que le greffon n'écrit jamais ; il
lit alors ce qui traînait en mémoire, et le port continue simplement à replier.

## Ce qu'aucune image ne départage

Des variantes du port sans l'instruction FMA rendent elles aussi les images de havsfunc, sur le rideau
de synthèse comme sur la cassette. La raison en est amusante. Avec les poids par défaut, tout coût est un
multiple de 1/60 : `alpha`, partagé entre trois voisinages, vaut 1/15, `beta` 1/4, et le reste 11/20.
Deux chemins sont donc séparés d'un soixantième au moins, bien plus qu'un arrondi, ou à égalité
parfaite. Et l'égalité parfaite de deux chemins différents ne se voit guère que dans les plages unies,
où les coûts, multiples de `beta`, se calculent sans arrondi. On garde pourtant l'écriture de la version
AVX2 : d'autres poids pourraient départager.

## Le calcul du port

Le greffon refait, pour chaque point et chaque direction, 45 différences de pixels : trois voisinages
de cinq pixels, entre trois couples de lignes. Le port n'en fait que trois. La somme d'un voisinage est
une somme glissante, qui sert à tous les points de la ligne, et les deux voisinages supplémentaires sont
ceux de la même direction en d'autres points, déjà calculés.

Les pixels d'une vidéo de 8 bits restent sur 8 bits et leurs sommes sur 16, ce qui suffit : trois
voisinages de sept pixels, entre trois couples de lignes, font 16 065 au plus. Avec plus de bits, il
en faut 16 pour les uns et 32 pour les autres. Une direction qui sortirait de l'image reçoit un coût
infini, et aucune boucle n'a de cas particulier. Ces deux idées viennent du noyau écrit pour ARM
(`src/eedi3/neon.rs`). Le code commun les a reprises, et un Intel qui a AVX2 y a gagné un cinquième du
temps de toute la chaîne.

Les coûts se calculent direction par direction, mais se lisent point par point, puisqu'un chemin avance
d'un point au suivant. On les range donc par tranches de 32 points, assez courtes pour rester dans le
cache L1.

EEDI3m borne aussi chaque total à 90 % du plus grand nombre représentable. Le port s'en passe : pour s'en
approcher, il faudrait un `gamma` si grand que la ligne droite, qui ne le paie jamais, l'emporterait
partout. Et il refuse un `alpha`, un `beta` ou un `gamma` qui ne soit pas un nombre fini, que le greffon
accepte et dont il ne tire rien de sensé.
