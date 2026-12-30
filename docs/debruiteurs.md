# Les deux débruiteurs : ce qu'il a fallu découvrir

L'image tient dans quelques ondes fortes, le bruit se répand sur toutes, et l'on retire à chacune ce
qu'il a dû lui donner : l'idée est expliquée dans `docs/comprendre.md` (« Le bruit, et les ondes »),
et le calcul dans `src/fft3dfilter.rs`, `src/dfttest.rs` et leurs pages. On ne trouvera ici que ce
qu'il a fallu découvrir pour rendre les octets de la référence.

QTGMC se sert de FFT3DFilter, d'A. G. Balakhnin, dit Fizick, ou de dfttest, de Kevin Stone, dit
tritical, au choix de `Denoiser`. La référence charge leurs portages pour VapourSynth, FFT3DFilter
R2, de Yusuke Nakamura et Fredrik Mellbin, et dfttest r7, de HolyWu. havsfunc ne leur donne que la
force du bruit, le nombre d'images et les plans à traiter, et laisse le reste à ses valeurs par
défaut :

| | FFT3DFilter | dfttest |
|---|---|---|
| Côté des blocs | 32 pixels | 16 pixels |
| D'un bloc au suivant | 22 pixels | 4 pixels |
| Images qui jugent ensemble | 1, 3 ou 5 | 1, 3 ou 5 |
| Fenêtre | un quart d'onde sur dix pixels à chaque bord | une cloche de Hann |
| Force du bruit | `sigma` = `Sigma` | `sigma` = 4 × `Sigma` |

Cette force se compte en niveaux de 8 bits. Quand la vidéo en a davantage, dfttest la ramène
lui-même à cette échelle, et `Sigma` garde son sens. FFT3DFilter compte en niveaux de la vidéo
qu'on lui donne ; havsfunc l'oublie, et n'ôte alors presque plus rien. Le port fait la conversion
([`ecarts.md`](ecarts.md#au-delà-de-8-bits)).

## Rendre la référence fidèle à elle-même

On ne peut suivre qu'un modèle qui se répète. Or, tels quels, les deux greffons ne rendent pas deux
fois la même image.

La première cause est FFTW, la bibliothèque qui fait leurs transformées. Elle connaît des milliers
de façons de les faire, et choisit la plus rapide en chronométrant la machine. D'un lancement à
l'autre le choix change, l'ordre des additions avec lui, et les derniers chiffres suivent. On fige
donc ce choix. FFTW sait écrire dans un fichier les plans qu'elle a retenus, qu'elle appelle sa
sagesse, et les relire : `tools/fftwf-wisdom.txt` est le nôtre. Le banc le relit avant de charger
les greffons, après la même initialisation des fils qu'eux, sans quoi FFTW le refuse. Il vaut pour
cette DLL et pour cette machine.

La seconde cause est un défaut de FFT3DFilter R2, dont on parle plus bas : il fait dépendre une
image de celle qu'on a calculée juste avant. Le banc fait donc tourner sur un seul fil les cas qui
débruitent.

## Les transformées

Les plans que la sagesse retient sont simples : une petite transformée d'un seul tenant sur chaque
ligne, une autre sur chaque colonne, une troisième d'une image à l'autre. `src/fftw/dft.rs` les
refait, avec des codelets que `tools/codelet2rs.py` a traduits des sources de FFTW 3.3.10. Deux
pièges s'y cachaient, que les empreintes ont fait voir.

**Le compilateur avait contracté.** La DLL de FFTW a été compilée par GCC, qui réunit de lui-même un
produit et les additions qui l'emploient en une seule opération, à un seul arrondi. Dans le code
machine de `n1fv_16`, on compte ainsi douze multiplications-additions là où la source en écrit
quatre. La traduction refait cette contraction.

**La bibliothèque C se trompait.** Le port se compile sous Windows avec les outils de MinGW, dont la
fonction `fmaf`, qui doit n'arrondir qu'une fois, arrondit deux fois dans un cas sur trois. C'est
elle qu'appelle `f32::mul_add` quand l'instruction n'est pas permise. Ces opérations passent donc
par un type, `Fma`, dans `src/fma.rs` : l'instruction là où elle est compilée, et ailleurs un calcul
en `f64`, juste sur toute machine.

## dfttest

Le greffon choisit son code selon le processeur, et l'on suit celui qu'il prend sur la machine de
référence, écrit pour AVX2. Il diffère de la version en C sur deux points. La division du filtre de
Wiener y devient un inverse approché (`src/simd/inverses.rs`), et l'addition d'un bloc aux autres
n'arrondit qu'une fois : la bibliothèque VCL, qui l'écrit, suppose sous Visual Studio que tout
processeur qui a AVX2 sait aussi le faire.

**Une révision pour les octets, une autre pour la licence.** La référence est la révision 7, passée
à la GPL 3 ; or la GPL 2 seule de FFT3DFilter interdit d'y joindre quoi que ce soit sous GPL 3. Le
port est donc écrit d'après la révision 6, sous GPL 2 ou ultérieure. Une seule chose les sépare dans
le calcul : l'inverse approché, que la 6 prend tel quel, et que la 7 affine d'un pas de Newton. Les
empreintes de la référence le montrent.

**Huit blocs de front.** Un pixel passe dans seize blocs, et chaque bloc dans deux longues
transformées. Le port les menait d'abord un par un, si bien qu'avec cinq images par bloc, dfttest
prenait à lui seul 85 % du temps. Or tous les blocs passent par les mêmes opérations, dans le même
ordre. On peut donc en loger huit dans un registre, un par voie, et faire d'un geste huit additions
(`src/simd/lanes.rs`). Nulle opération ne mêle deux voies : chaque bloc garde les arrondis qu'il
aurait eus seul, et l'image ne change pas d'un octet.

Encore fallait-il remplir les registres sans y perdre ce qu'on gagne. Un bloc commence quatre pixels
après le précédent ; le premier pixel de huit blocs voisins est donc en 0, 4, 8… 28, et il faudrait
aller les chercher un par un. On range alors chaque ligne en quatre files : les pixels 0, 4, 8…,
puis 1, 5, 9…, et ainsi de suite. Dans une file, ces huit-là se touchent, et se lisent d'un coup.

Enfin, on ne garde d'un bloc que l'image du milieu. Le port ne refait donc que ses pixels, et laisse
les autres à l'état d'ondes.

**Un reflet sur du vide.** dfttest entoure chaque plan de son reflet. Quand le plan, de 13 pixels ou
moins, est plus étroit que la marge à remplir, le reflet va chercher des pixels que personne n'a
encore écrits, et y trouve ce qui traînait en mémoire. Le port replie l'image une fois de plus.

## FFT3DFilter

La DLL est l'œuvre de Visual Studio, avec l'option `/fp:fast`, qui permet au compilateur de traiter
les nombres à virgule comme ceux de l'algèbre : il peut changer l'ordre des opérations, et même en
supprimer. Il ne s'en est pas privé. Là où il s'écarte de la source, le port suit le code machine,
lu au désassembleur.

**Le cosinus de la fenêtre.** La source écrit `cosf(pi * (i - ow + 0.5f) / (ow * 2))`. Le
compilateur a remplacé la division par un inverse approché, et le cosinus par un des siens, qui en
calcule quatre d'un coup (à l'adresse 0x257f0 de la DLL, et 0x26180 pour AVX, avec les mêmes
opérations). La fenêtre monte sur dix pixels, et dix n'est pas un multiple de quatre : les deux
derniers passent par la division juste et par le `cosf` ordinaire. Le port refait les deux
(`src/fft3dfilter/window.rs`). Pour ces derniers, un cosinus en `f64` arrondi en `f32` rend le
`cosf` de Windows.

**Un tiers pour un tiers.** Sur trois images, la source additionne tout, l'aplat compté trois fois,
puis multiplie par 0,333... Le compilateur a tenu 3 × 0,333... pour un, et ajoute l'aplat après
coup.

**Sur cinq images**, il a pris trois libertés (à 0x21520) : les `(-a + b) * k` de la source sont
devenus des `b * k - a * k`, les sommes ne se font plus dans l'ordre écrit, et l'aplat s'ajoute, là
encore, après le produit. `over_five`, dans `src/fft3dfilter/wiener.rs`, suit cet ordre-là.

**Un seul fil.** `FftThreads` ne change dans la référence que les plans de FFTW. Le port calcule
comme avec `FftThreads=1`, le défaut.

### Les premières colonnes

FFT3DFilter R2 a aussi un défaut, que le port ne reproduit pas. Pour préparer une image, il recopie
chaque ligne dans un tampon, entre deux reflets ; mais il écrit celui de gauche avant d'y copier la
ligne. Ce reflet reprend donc la ligne qui s'y trouvait, celle de l'image traitée juste avant, et
pour la première, du blanc qui a servi à préparer l'aplat. Les dix premières colonnes de la sortie
dépendent alors de l'ordre des calculs : une même image, calculée seule ou après trois autres,
diffère sur 297 pixels.

Le port copie la ligne d'abord, comme le FFT3DFilter d'AviSynth dont R2 descend. Sur une vidéo
ordinaire, il diffère donc de havsfunc près du bord gauche, et l'erreur est du côté de FFT3DFilter
R2.

Comment vérifier le reste, si la référence se trompe à cet endroit ? Quand les colonnes 1 à 22 de
chaque plan sont blanches dans toutes les images, ce que le défaut relit vaut ce que le bon reflet y
mettrait, et la référence rend exactement le calcul juste. C'est sur une telle source que l'on
compare : l'option `--white-left` du banc peint en blanc les 64 premières colonnes.

Au-delà de 8 bits, cela ne suffit pas toujours. Avec `DenoiseMC=True`, les images voisines sont
d'abord recalées par MCompensate, dont les fenêtres n'ont pas toujours une somme de un tout à fait :
le blanc en sort un peu moins blanc, et le défaut relit autre chose que ce que le bon reflet y
mettrait. Il reste un niveau d'écart dans les dix premières colonnes, et là seulement.

## Comment on le vérifie

- `tools/dfttest_pins.py` et `tools/fft3dfilter_pins.py` relèvent, dans les DLL de la référence, les
  empreintes des transformées et des filtres entiers, sur des images de synthèse. Les essais du
  dépôt les retrouvent sans avoir besoin de la référence.
- `tools/compare_havsfunc.py` compare les images à celles de havsfunc, octet pour octet : 23
  réglages avec dfttest (`tools/cases/noise.txt`), 23 avec FFT3DFilter (`fft3d.txt`, avec
  `--white-left`), dont Placebo, Very Slow, `EZDenoise` et `EZKeepGrain`, qui le choisissent
  d'eux-mêmes, et deux de chaque dans tous les formats.
- `tools/fuzz_havsfunc.py --noise` tire d'autres réglages au sort.

Reste l'inverse approché, qui est celui du processeur : d'un fabricant à l'autre, la sortie de la
référence change, et celle du port avec elle. Ailleurs que sur x86-64, le port refait la réponse
d'un Intel.

## Ce qu'ils coûtent

En cycles par pixel de luma, les trois plans d'une image filtrés, sur le PC du projet (Core
i3-8130U, AVX2, un fil) :

| Images qui jugent ensemble | FFT3DFilter | dfttest |
|---|---|---|
| 1 | 207 | 150 |
| 3 | 221 | 370 |
| 5 | 232 | 560 |

FFT3DFilter garde les ondes de chaque image, qui servent aussi à juger ses voisines : cinq images ne
lui coûtent guère plus qu'une. dfttest décompose le temps avec l'espace, et doit tout refaire pour
chaque image. Il coûtait de cinq à sept fois plus tant que ses blocs passaient un par un. Ceux de
FFT3DFilter y passent encore ; le même remède leur irait, mais les siens ne se suivent pas d'assez
près pour se ranger en files.
