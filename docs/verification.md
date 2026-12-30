# Vérifier et mesurer

Le README promet deux choses : les mêmes images que havsfunc r33, et plus vite. Cette page dit
comment on s'en est assuré, et comment le refaire.

## Ce qui a été comparé

Le port et havsfunc reçoivent les mêmes images et les mêmes réglages, et `y4mdiff` compare
leurs sorties octet par octet. Chaque réglage essayé donne 40 images désentrelacées, à partir
de 20. Sont identiques :

- les préréglages Slower, Slow, Medium, Fast, Faster, Very Fast, Super Fast,
  Ultra Fast et Draft, en 4:2:2 ;
- Slower et Very Fast en 4:2:0, en 4:4:4 et en gris, Super Fast aussi (avec les
  trois emplacements de chroma du 4:2:0) ;
- les huit recherches de MAnalyse (`Search` de 0 à 7, avec `SearchParam` et
  `PelSearch`), `PLevel` 1 et 2, `TrueMotion` ;
- le réaffûtage et sa limitation : `Sharpness`, `SMode`, `SLMode` de 0 à 4,
  `SLRad`, `SOvs`, `SVThin`, `Sbb`, `Precise` ;
- `Lossless` 1 et 2, `Border`, dans les deux ordres de trames ;
- `InputType` 1, 2 et 3, avec ou sans `ProgSADMask`, dans les deux ordres de
  trames et dans tous les formats (en gris, havsfunc refuse ProgSADMask, et le
  port aussi) ;
- `SourceMatch` 1, 2 et 3 avec ses réglages (`MatchPreset`, `MatchPreset2`,
  `MatchEdi`, `MatchEdi2`, `MatchTR2`, `MatchEnhance`), dans tous les formats et
  avec chaque `InputType` ;
- `ShutterBlur` 1, 2 et 3 (le flou de bougé de MFlowBlur, les vecteurs affinés
  de MRecalculate et le masque de mouvement de MMask), avec `ShutterAngleSrc`,
  `ShutterAngleOut`, `SBlurLimit` et `FPSDivisor`, les huit recherches et tous
  les formats ;
- la taille des blocs (`BlockSize` de 4 à 64) et leur recouvrement (`Overlap`),
  nul compris, sauf avec la limitation temporelle du réaffûtage (voir plus bas) ;
- `DCT` de 1 à 10, la mesure de l'écart entre blocs de MAnalyse et de
  MRecalculate : la SATD de x264 (modes 5 à 10) et le DCT de FFTW (modes 1 à 4,
  pour des blocs de 4 à 128 pixels), seuls ou mêlés à la SAD ;
- le quart de pixel (`SubPel=4`), dont MSuper bâtit seize sous-plans, avec les
  préréglages, les recherches, `DCT`, `Lossless`, `SourceMatch`, `InputType`,
  `ShutterBlur` et tous les formats, et les trois filtres qui calculent entre les
  pixels (`SubPelInterp` de 0 à 2) ;
- `EdiExt`, une interpolation faite ailleurs, qui prend la place de celle de NNEDI3 :
  un clip dans havsfunc, ici un fichier y4m de la taille de l'entrée, avec deux images
  pour chaque image entrelacée (`EdiExt=interpolee.y4m`) ;
- NNEDI3 sur ses 354 réglages atteignables depuis QTGMC
  (`tools/sweep_nnedi3.py`) ;
- EEDI3 (`EdiMode='eedi3'` et `'eedi3+nnedi3'`, où NNEDI3 sert à sa
  vérification verticale), `EdiMaxD` de 1 à 40 et les réglages que QTGMC lui
  transmet (`alpha`, `beta`, `gamma`, `nrad`, `vcheck`), en interpolation
  principale comme dans SourceMatch (`MatchEdi`, `MatchEdi2`) ;
- le débruitage (`NoiseProcess` 1 et 2) par FFT3DFilter, le débruiteur par
  défaut, et par dfttest, et ses réglages : `Sigma`, `NoiseTR`, `ChromaNoise`,
  `DenoiseMC`, `NoiseDeint='bob'` ou le tissage par défaut, `StabilizeNoise`,
  `GrainRestore`, `NoiseRestore`, `ShowNoise`, `EZDenoise`, `EZKeepGrain`, avec
  `InputType`, `Border`, `Lossless`, dans les deux ordres de trames et dans tous
  les formats (voir plus bas) ;
- `ShowSettings`, les réglages finaux écrits sur l'image par `text.Text`, dans
  la police Terminus de VapourSynth, chaque valeur écrite comme Python l'écrit
  (`Sharpness=1` si on a donné 1, `Sharpness=1.0` par défaut).

Une vidéo de 9 à 16 bits se juge de même, à une précaution près, dont on parle [plus
bas](#au-delà-de-8-bits). Ne sont pas portés le débruiteur KNLMeansCL, qui calcule sur la carte
graphique, et le bruit inventé de `NoiseDeint=generate`, que havsfunc tire au hasard à chaque
lancement. Le programme s'arrête alors en nommant ce qui manque. Les
rares cas où le port fait exprès autrement que havsfunc, et ce que havsfunc avait lui-même
changé au script d'AviSynth, sont dans [`ecarts.md`](ecarts.md).

Le débruitage a demandé de rendre d'abord la référence fidèle à elle-même : tels quels, dfttest
et FFT3DFilter ne rendent pas deux fois la même image. FFT3DFilter R2 a en outre un défaut, que
le port ne reproduit pas, et qui fait dépendre les dix premières colonnes d'une image de celle
qu'on a calculée juste avant. Quand on débruite, le port et havsfunc diffèrent donc près du
bord gauche, et l'erreur est du côté de FFT3DFilter R2. Rendus comparables, les deux programmes
donnent les mêmes images dans 46 réglages, et dans deux de plus par débruiteur pour chacun des
formats. [`debruiteurs.md`](debruiteurs.md) raconte comment.

Les modes `DCT` 1 à 4 méritent un mot. MVTools y calcule un DCT en virgule flottante, qu'il
confie à FFTW : un seul arrondi différent changerait parfois le vecteur retenu. Pour toutes les
tailles de bloc, de 4 à 128 pixels, le plan que FFTW choisit n'est fait que de codelets
scalaires, des suites fixes d'additions et de multiplications en `float` (jusqu'à 32, une
transformée d'un seul tenant ; pour 64 et 128, une passe de Cooley-Tukey sur des transformées
de 8). `src/fftw/codelets.rs` en est la traduction mot pour mot, produite par
`tools/codelet2rs.py` à partir des sources de FFTW 3.3.10, et `src/fftw/dct.rs` les assemble
avec la table de facteurs de rotation que FFTW calcule en double ; on retrouve les coefficients
de la bibliothèque au bit près (90 000 blocs comparés jusqu'à 32, et le test `dct_matches_fftw`
pour toutes les tailles, dont `tools/fftw_pins.py` tire les empreintes de la DLL de référence).
Rust n'enchaîne jamais un produit et une somme en une seule opération sans qu'on le lui
demande : le calcul est le même sur tout matériel.

Le port reproduit aussi deux bizarreries de havsfunc. En `InputType` 2 ou 3 sans ProgSADMask
(Fast et au-delà), une source d'un nombre impair d'images donne une image de plus en sortie :
`ShufflePlanes` prend la longueur de la réinterpolation, qui compte une image de plus que la
source ; avec `SourceMatch`, c'est vrai même avec ProgSADMask, sa propre réinterpolation
donnant sa longueur à la sortie, et l'image en trop reçoit la correction de `Rep2` calculée sur
l'image précédente. Et si l'ordre effectif des trames est BFF, les deux dernières images de
cette réinterpolation sont échangées, parce que `DoubleWeave` marque TFF sa dernière image
(voir [`pipeline-qtgmc.md`](pipeline-qtgmc.md)).

Un réglage, en revanche, ne se compare pas : `Overlap=0` avec la limitation temporelle du
réaffûtage (`SLMode` 2 ou 4, la valeur par défaut de Placebo à Very Fast). Sans recouvrement,
MCompensate copie ses blocs sans fenêtres, avec une fonction de MVTools v24 qui prend la
largeur du bloc pour le pas de l'image (`nDstPitch = width;` dans `CopyCode.cpp`). Seule la
première ligne de chaque rangée de blocs est écrite ; les autres gardent ce que contenait le
tampon que VapourSynth a recyclé : des zéros sur la première image, des restes d'images
précédentes ensuite. La sortie de havsfunc dépend alors de la mémoire, et le port fait la copie
voulue. En blocs de 4, les premières lignes de chaque rangée sont identiques des deux côtés
(1728 sur 1728, sur 12 images), toutes les autres diffèrent dès que MVTools compense. Avec
`SLMode` 0, 1 ou 3, MCompensate n'est pas appelé, et `Overlap=0` donne les mêmes images que
havsfunc.

## Refaire les comparaisons

Il y faut un Python avec VapourSynth, havsfunc r33 et ses greffons : MVTools, znedi3, EEDI3m,
fmtconv, RemoveGrain et MiscFilters, dfttest et FFT3DFilter pour le débruitage, BestSource enfin
pour lire la vidéo. Nos vérifications ont été faites avec VapourSynth R76 et MVTools v24. L'atelier
d'aujourd'hui, VapourSynth R82 et MVTools v29, donne les mêmes octets sur les 402 cas que nous lui
avons repassés, tous sans débruitage. Il n'a plus dfttest : la dernière version de ce greffon est de
2020, et depuis R80 VapourSynth ne charge plus ceux qui parlent son ancienne interface.

havsfunc r33 demande une retouche de trois arguments. Il passe à MVTools `_lambda` et `_global` :
sous l'API 3 de VapourSynth, le soulignement initial était retiré, ce qui permettait de nommer un
argument comme un mot réservé de Python. VapourSynth ne le retire plus, et MAnalyse comme
MRecalculate refusent l'appel. Les outils supposent ces arguments réécrits en `**{'lambda': ...}` et
`**{'global': ...}` (lignes 1212, 1213 et 1514 de `havsfunc.py`), sans rien changer d'autre.

Quant à la vidéo, le match dont on se sert [plus bas](#la-vitesse) convient, à deux retouches près.
Il porte la marque d'une vidéo entrelacée, et VapourSynth croit cette marque plutôt que le réglage
`TFF`, si bien qu'un essai en `TFF=False` n'aurait pas de sens ; et sa largeur est un multiple de
32, sur quoi `mv.Mask` lit une mémoire que personne n'a écrite
([`ecarts.md`](ecarts.md#ce-que-le-port-fait-autrement-exprès) parle de l'un et de l'autre). On ôte
donc la marque, et l'on recadre :

    ffmpeg -i soccer_i.y4m -vf crop=688:560:8:8,setfield=prog -f yuv4mpegpipe SOURCE

    python -I tools/compare_havsfunc.py SOURCE 20 HAVSFUNC_DIR \
        target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR [CASES]
    python -I tools/sweep_nnedi3.py SOURCE target/release/qtgmc.exe \
        target/release/y4mdiff.exe WORK_DIR

Sans CASES, le premier compare les préréglages. Les autres listes validées sont dans `tools/cases/`,
une par famille de réglages (`search.txt`, `sharpness.txt`, `lossless.txt`, `border.txt`,
`srchclip.txt`, `inputtype.txt`, `sourcematch.txt`, `shutterblur.txt`, `dct.txt`, `blocks.txt`,
`eedi3.txt`, `showsettings.txt`, `subpel.txt`, `noise.txt`, `repair.txt`, `temporal.txt`) ;
`formats.txt` se passe sur des sources en 4:2:0, en 4:4:4 et en gris. `fft3d.txt` se passe avec
`--white-left`, et `fft3d_formats.txt` de même sur les sources de `formats.txt` (voir
[`debruiteurs.md`](debruiteurs.md)) ; `images.txt`, sur les quatre petits films [dont on
parlera](#sans-vapoursynth). Avec `--scene-cuts`, on juge l'option du même nom, contre un havsfunc
dont on a corrigé l'argument. L'outil compare aussi la cadence écrite dans les en-têtes.

Ces listes ne contiennent que ce à quoi l'on a pensé. Un autre outil tire au sort la vidéo et
les réglages, bons ou mauvais, et compare de même :

    python -I -X utf8 tools/fuzz_havsfunc.py HAVSFUNC_DIR \
        target/release/qtgmc.exe WORK_DIR --seed=1 --count=300

Une même graine redonne les mêmes cas. Avec `--noise`, il tire aussi le débruitage ; avec
`--cuts`, il juge `--scene-cuts` ; avec `--bits=10`, ses vidéos ont 10 bits. Ce qu'il a trouvé est
raconté dans [`ecarts.md`](ecarts.md).

Pour savoir ce que pèse une différence entre havsfunc et le script d'AviSynth,
`tools/havsfunc_original.py` remet dans havsfunc les pièces de l'original, une à une ou toutes
ensemble, et calcule la sortie. Le script d'AviSynth lui-même tourne avec
`tools/bench_speed.py --avisynth`, dont il est question [plus bas](#la-vitesse).

## Au-delà de 8 bits

Dès qu'une vidéo a plus de 8 bits, havsfunc se trompe en quelques endroits, et [une autre
page](ecarts.md#au-delà-de-8-bits) dit lesquels. On ne peut donc plus le prendre pour juge tel quel.
`tools/havsfunc_deep.py` y remet les bonnes formules, et rien d'autre ; `compare_havsfunc.py` et
`fuzz_havsfunc.py` s'en servent dès que la source a plus de 8 bits. Et comme on a surtout des vidéos
de 8 bits sous la main, le premier sait en approfondir une :

    python -I tools/compare_havsfunc.py SOURCE 8 HAVSFUNC_DIR \
        target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR CASES --bits 16

Il n'aurait pas suffi de multiplier ses pixels par 256. Les derniers bits seraient restés nuls
partout, et une faute qui ne touche qu'eux aurait passé inaperçue. L'outil les remplit d'un motif
qui change d'un point à l'autre et d'une image à l'autre.

Toutes les listes y sont passées, à 10 et à 16 bits, et une partie à 9 et à 12 : partout où ce juge
répond, le port rend ses octets. Le hasard y a ajouté 1 160 cas, aux mêmes profondeurs, sans rien
trouver que la faute de FFT3DFilter dont on parle plus bas.

Le juge ne répond pas toujours. `mv.Mask` refuse plus de 8 bits, ce qui écarte `ProgSADMask` et
`SBlurLimit`. fmtconv ne sait pas écrire 14 bits, si bien que havsfunc les refuse ; le port les
accepte, et les calcule comme les autres. Enfin, quand FFT3DFilter ôte le bruit sur des images
recalées (`DenoiseMC=True`), des pixels des dix premières colonnes diffèrent d'un niveau, et c'est
sa faute ([`debruiteurs.md`](debruiteurs.md#les-premières-colonnes) dit pourquoi).

Reste une question qu'on peut poser sans juge. Multiplions par 256 tous les pixels d'une vidéo de 8
bits : c'est la même vidéo, sur 16 bits, et QTGMC doit la rendre pareille, aux arrondis près. `cargo
test` s'en assure sur un petit film, avec douze jeux de réglages, dont deux qui passent par
`mv.Mask`. Nous avons mis cet essai-là aussi à l'épreuve : cinquante lignes du port tiennent compte
de la profondeur, et on les a faussées une à une. Il a pris quarante-deux de ces fautes. Les
empreintes de la section suivante en ont arrêté quatre autres, et les essais des filtres, trois. La
dernière ne touchait qu'une étape dont l'image ne dépend pas.

## Sans VapourSynth

Il ne devrait pas falloir monter tout cet atelier pour savoir si une machine calcule juste. Le
jugement de havsfunc voyage donc avec le code :

    cargo test --release

Parmi les essais que cette commande lance, `tests/images.rs` dessine quatre petits films entrelacés,
toujours les mêmes, deux de 8 bits, un de 10 et un de 16. Il les désentrelace de cinquante façons,
et compare l'empreinte de chaque sortie à celle qu'on lit dans `tools/cases/images.txt`. Ces
empreintes sont celles des images de havsfunc : `compare_havsfunc.py` a jugé les mêmes réglages sur
les mêmes films, que l'essai laisse dans `target/tmp`. Pour quelques réglages, havsfunc ne peut
servir de juge que sur une partie des films ; la liste dit pourquoi.

Un filet ne vaut que par ce qu'il arrête. Nous y avons donc jeté des fautes, une à la fois, trente en
tout : un coefficient faux d'un centième, une pénalité trop forte d'une unité, un arrondi oublié, un
seuil pris pour un autre. La première liste en laissait passer cinq. Un obturateur trop peu ouvert ne
déplaçait aucun pixel, et rien, dans les films, ne mettait à l'épreuve la recherche élargie, que
MVTools réserve aux blocs qui ne ressemblent à rien. On a ouvert l'obturateur en grand, on a fait
filer un carré blanc dans la nuit, et les trente fautes ont été prises.

`tests/images.rs` donne au programme des images toutes nues. Un autre essai, `tests/ffmpeg.rs`,
s'occupe de la commande de tous les jours, où ffmpeg lit la vidéo et enregistre le résultat : il
vérifie que les images sont les mêmes, que le son les accompagne au bon moment, qu'un extrait
commence où on l'a demandé, et qu'un échec est annoncé sans rien effacer. Comme il lui faut ffmpeg,
il ne part que si on le demande :

    cargo test --release --test ffmpeg -- --ignored

Le premier de ces essais juge aussi un programme déjà compilé, par exemple celui d'une archive téléchargée,
pourvu qu'on le lui nomme. Sous Linux et macOS :

    QTGMC=dossier/qtgmc cargo test --release --test images

et sous Windows, dans l'invite de commandes :

    set QTGMC=dossier\qtgmc.exe
    cargo test --release --test images

Sur un processeur AMD, il n'exige que vingt-sept des cinquante réglages. Les autres passent par
NNEDI3 ou par un débruiteur, qui demandent au processeur des inverses approchés, et les derniers
chiffres de ces inverses changent d'un fabricant à l'autre (voir
[plus bas](#selon-le-processeur)).

GitHub refait ces essais à chaque changement du code, sur cinq sortes de machines : Windows, Linux
et macOS, à processeur Intel ou AMD comme à processeur ARM. Il les refait une sixième fois en 32
bits, sous Windows. Le programme de chaque archive y passe à son tour avant d'être publié. Les deux
recettes sont dans `.github/workflows/`.

    cargo clippy --release --all-targets

Clippy, l'analyseur de code de Rust, ne doit rien signaler. Les lints que le projet écarte pour
tout le code, parce qu'ils l'éloigneraient du code de référence ou feraient réécrire des
boucles mesurées, sont justifiés dans la table `[lints.clippy]` de `Cargo.toml` ; les autres
exceptions sont posées sur la fonction ou la constante qu'elles concernent, avec leur raison.

## La vitesse

Pour qu'on puisse refaire la mesure, il faut une vidéo que chacun puisse avoir. Nous avons pris un
match de football de la [collection de Xiph](https://media.xiph.org/video/derf/),
`soccer_4cif.y4m` : dix secondes, 704 pixels sur 576, soixante images par seconde. ffmpeg en fait une
vidéo entrelacée, comme l'aurait fait une caméra, en ne gardant de chaque image qu'une ligne sur
deux :

    ffmpeg -i soccer_4cif.y4m -vf "interlace=scan=tff:lowpass=off,setsar=12/11" \
        -f yuv4mpegpipe soccer_i.y4m
    ffmpeg -i soccer_i.y4m -vf format=yuv422p -f yuv4mpegpipe soccer_422.y4m

    python -I tools/bench_speed.py soccer_i.y4m HAVSFUNC_DIR VSPIPE \
        target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR \
        --jetpack CONVERT_DIR --avisynth LOADER.avs --ffmpeg FFMPEG

Quatre programmes reçoivent les mêmes images et jettent leur sortie : le port ; vs-jetpack, et
havsfunc r33 qu'il remplace, tous deux sous VapourSynth ; QTGMC enfin, sous AviSynth+. Ils passent
chacun à leur tour, trois fois sur 20 images et trois fois sur 200, et mènent à tour de rôle, car un
processeur va plus vite quand il est frais ; on garde les médianes, et l'écart entre les deux
longueurs donne la cadence, sans le temps du démarrage. Voici ce qu'on obtient, en images par
seconde, sur un portable à processeur Intel i3-8130U, de 2018 (deux cœurs, quatre fils), que rien
d'autre n'occupait. Les deux dernières colonnes disent ce qu'il en coûte de temps de processeur pour
100 images, et de mémoire, aux quatre programmes dans le même ordre. (La mémoire du port a été
remesurée pour la 0.5.0, où il en prend
[trois fois moins](pipeline-qtgmc.md#la-réserve-de-mémoire).)

| Réglages | Port | vs-jetpack | havsfunc r33 | AviSynth+ | Processeur (s) | Mémoire (Mo) |
|---|---|---|---|---|---|---|
| ordinaires (`Preset=Slower`) | 51,2 | 35,6 | 29,3 | 30,0 | 6,4 / 11,1 / 13,7 / 13,3 | 171 / 501 / 515 / 414 |
| `Preset=Slow` | 66,2 | 52,4 | 44,7 | 46,2 | 4,3 / 7,7 / 9,0 / 8,9 | 135 / 452 / 504 / 397 |
| `Preset=Medium` | 87,8 | 69,3 | 60,0 | 55,9 | 3,2 / 5,8 / 6,7 / 7,4 | 94 / 339 / 375 / 329 |
| `Preset=Fast` | 127,0 | 89,1 | 74,4 | 62,3 | 2,7 / 4,6 / 5,4 / 6,4 | 85 / 316 / 342 / 250 |
| `Preset=Faster` | 161,7 | 129,4 | 105,1 | 91,6 | 2,1 / 3,2 / 3,8 / 4,4 | 81 / 305 / 334 / 207 |
| `Preset="Very Fast"` | 172,9 | 146,5 | 119,3 | 104,8 | 2,0 / 2,9 / 3,4 / 3,8 | 81 / 305 / 333 / 208 |
| `Preset="Super Fast"` | 196,9 | 165,6 | 160,6 | 139,6 | 2,1 / 2,6 / 2,5 / 2,9 | 65 / 302 / 288 / 157 |
| `Preset="Ultra Fast"` | 195,1 | 163,4 | 161,7 | 136,8 | 2,0 / 2,6 / 2,5 / 2,9 | 65 / 301 / 288 / 161 |
| `Preset=Draft` | 841 | 608 | 468 | 560 | 0,5 / 0,8 / 0,9 / 0,7 | 41 / 251 / 236 / 97 |

La même vidéo en 4:2:2, le format de beaucoup de cassettes numérisées :

| Réglages | Port | vs-jetpack | havsfunc r33 | AviSynth+ | Processeur (s) | Mémoire (Mo) |
|---|---|---|---|---|---|---|
| ordinaires (`Preset=Slower`) | 43,3 | 29,0 | 20,9 | 24,6 | 7,8 / 13,8 / 18,9 / 16,1 | 220 / 618 / 623 / 600 |
| `ThSCD1=300 ChromaMotion=False` | 51,5 | 36,5 | 30,5 | 30,9 | 6,3 / 11,0 / 13,1 / 12,5 | 186 / 542 / 612 / 570 |
| `Preset=Faster` | 134,8 | 106,6 | 83,3 | 76,7 | 2,5 / 3,8 / 4,8 / 5,3 | 98 / 332 / 377 / 261 |

Le port va donc de 1,2 à 1,5 fois plus vite que vs-jetpack, de 1,2 à 2,1 fois plus vite que
havsfunc, et de 1,4 à 2,0 fois plus vite que QTGMC sous AviSynth+. L'écart avec havsfunc se creuse
en 4:2:2 quand la chroma prend part à la recherche du mouvement : ses blocs y ont 8 pixels sur 16,
une taille pour laquelle le MVTools de VapourSynth n'a pas de fonction vectorielle toute prête,
quand celui d'AviSynth en a une. Avec l'ancien MVTools v24, il serait plus grand encore : havsfunc
n'y rendait que 15 images par seconde.

Le port et havsfunc rendent les mêmes octets, et l'outil s'en assure avant chaque mesure. Les deux
autres, non. vs-jetpack est une réécriture, et ses réglages ne sont pas ceux de QTGMC ; l'un de ses
auteurs publie [de quoi les traduire](https://github.com/emotion3459/qtgmc-convert), en prévenant
que l'image différera, et c'est ainsi qu'on l'a mesuré. Avec les réglages qu'il prend de lui-même,
il fait appel à un réseau de neurones bien plus gros, et ne rend que 4 images par seconde sur ce
portable. Quant aux greffons d'AviSynth+, ils n'arrondissent pas comme ceux de VapourSynth, et leurs
images s'écartent des nôtres, en moyenne, d'un peu moins d'un niveau sur 255
([`ecarts.md`](ecarts.md#loriginal-exécuté) dit d'où cela vient).

C'est pourtant bien le même travail, à deux réglages près. Le préréglage Ultra Fast d'AviSynth part
de Yadif : on lui a demandé `EdiMode=NNEDI3`, comme aux autres. Et AviSynth+ nous laisse le soin de
partager le calcul entre les cœurs : on a essayé une vingtaine de réglages, et gardé celui qui lui
allait le mieux sur cette machine, `Prefetch(6)` à la fin du script et `EdiThreads=1` dans QTGMC.
C'étaient les ateliers de décembre 2026 : d'un côté VapourSynth R82, MVTools 29 et vs-jetpack
3.0.0 ; de l'autre AviSynth+ 3.7.6, MVTools 2.7.50, MaskTools 2.3, RgTools 1.3, NNEDI3 0.9.4.70, et
le QTGMC 3.396s qu'entretient real.finder.

Les mêmes programmes ont fait le même match sur une station de travail de 2017, dont le processeur a
quatre cœurs et huit fils (Xeon E3-1505M v6). Le port y rend 127 images par seconde avec les
réglages ordinaires, vs-jetpack 88, havsfunc 65 et AviSynth+ 56 ; avec `Preset=Faster`, 379, 277,
174 et 140.

Au-delà de 8 bits, un pixel pèse deux octets : le processeur en mène deux fois moins de front, et
tout le monde ralentit. Voici le même match sur le petit portable, porté à 10 et à 16 bits. Ce sont
les films que `compare_havsfunc.py` écrit dans son dossier de travail quand on lui donne `--bits`.
Les lignes de 8 bits refont une mesure du premier tableau, un autre jour ; les trois programmes y
vont un peu moins vite, et ce sont les rapports qu'il faut regarder :

| Réglages | Bits | Port | vs-jetpack | havsfunc r33 | Processeur (s) | Mémoire (Mo) |
|---|---|---|---|---|---|---|
| ordinaires (`Preset=Slower`) | 8 | 50,6 | 35,1 | 28,2 | 6,5 / 11,2 / 13,8 | 171 / 505 / 516 |
| | 10 | 35,4 | 25,2 | 16,2 | 10,3 / 15,4 / 24,1 | 331 / 836 / 871 |
| | 16 | 30,4 | 25,1 | 16,0 | 12,3 / 15,5 / 24,4 | 332 / 839 / 867 |
| `Preset=Faster` | 8 | 153,5 | 124,7 | 100,7 | 2,2 / 3,3 / 3,9 | 81 / 306 / 335 |
| | 10 | 99,0 | 82,9 | 48,2 | 3,6 / 4,8 / 8,1 | 156 / 438 / 503 |
| | 16 | 90,5 | 81,6 | 48,5 | 4,0 / 4,9 / 8,0 | 155 / 440 / 506 |

Une vidéo de 10 bits demande donc au port moitié plus de temps qu'une de 8, et une vidéo de 16 bits
deux tiers de plus. Il reste devant, mais vs-jetpack se rapproche à mesure que les bits s'ajoutent :
le port allait 1,4 fois plus vite que lui avec les réglages ordinaires, il ne va plus que 1,2 fois
plus vite à 16 bits, et 1,1 fois avec `Preset=Faster`. Sur havsfunc, au contraire, l'avance grandit.
Et il se contente, sur cette machine, de deux fois et demie à trois fois moins de mémoire que les
deux autres.

Ces nombres ne valent que pour cette vidéo et cette machine. Une image floue ou bruitée ménage NNEDI3
et change les proportions ; un processeur qui a plus de cœurs aussi. Ce portable lui-même change
d'allure : ses cadences bougent parfois de 20 % d'un jour à l'autre, les rapports beaucoup moins. Et
l'on ne compte ici ni la lecture de la vidéo d'origine, ni son enregistrement, qui peut demander à lui
seul autant de travail.

Tout cela est l'œuvre du processeur seul. Avec `opencl=True`, la puce graphique en prend une part, et
[`carte-graphique.md`](carte-graphique.md#ce-quon-y-gagne) dit ce qu'on y gagne.

## Les images en vol, et le tube

Sur l'entrée standard, qtgmc ne peut ni revenir en arrière ni connaître la longueur du flux.
Une seule chaîne de filtres le traite pourtant, comme un fichier : elle croit son entrée sans
fin, la lit dans une fenêtre qui avance avec le calcul, et une image n'est calculée qu'une fois
lues les 16 qui la suivent. Quand le flux s'arrête, une seconde chaîne rend les dernières
images, avec les 16 précédentes devant elles. Or QTGMC ne regarde jamais à plus de 8 images de
distance, et à 3 en Slower : le résultat est donc identique à celui du fichier entier. Les
tests le vérifient. Un fil lit l'entrée pendant le calcul ; lui et la fenêtre ne gardent que 65
à 100 images selon le nombre de fils, 77 Mo au plus en 688x560. Pour une source progressive
(`InputType` 1 à 3), ces distances doublent : le calcul va à la cadence de l'entrée, et le même
voisinage y couvre deux fois plus d'images.

Le calcul se répartit entre images, comme dans VapourSynth : `--requests` fixe le nombre
d'images en vol, par défaut deux par fil d'exécution (24 au plus), et chaque fil prend des
tranches d'images consécutives. Un fil qui a besoin d'une image intermédiaire qu'un autre est
en train de calculer l'attend, sans rien faire d'autre. Plus le graphe est profond, plus deux
tranches voisines partagent d'images intermédiaires, et plus ces attentes coûtent.
`SourceMatch` 2 et 3 gagnent donc à des tranches plus longues : sur quatre fils,
`--requests 16` fait passer SourceMatch=3 de 6,7 s à 5,3 s sur 100 images du match de football,
mais demande deux fois plus de mémoire, 640 Mo au lieu de 300. Les autres réglages n'y gagnent
rien : la valeur par défaut reste donc deux par fil.

## Selon le processeur

Chaque noyau coûteux existe en plusieurs versions, comme dans les greffons d'origine. La
version scalaire, en Rust portable, sert de référence aux tests et de chemin sur les autres
architectures. La version x86-64 est écrite en intrinsèques : SSE2, socle de tout processeur
x86-64, pour MVTools et fmtconv, avec une variante AVX2 pour leurs noyaux les plus lourds (la
recherche de MAnalyse, la SAD, MDegrain et MCompensate, le demi-pixel de MSuper, le flou
gaussien) ; AVX2 pour KOBSF et pour les petits étages (mélanges, flou 3x3, clip de recherche,
bornage) ; AVX2 et FMA pour NNEDI3 et pour le réaffûtage. Les variantes AVX2 sont choisies à
l'exécution si le processeur les a. La version d'ARM, pour les Mac récents, est écrite en NEON,
présent dans tout processeur aarch64 : elle couvre les mêmes étages, plus le chemin d'EEDI3.
Les tests comparent chaque version vectorielle à sa version scalaire. Sans FMA matériel, un
chemin logiciel arrondit exactement comme l'instruction FMA, mais il coûte cher : en forçant
les chemins de base, la commande conseillée pour une cassette va quinze fois moins vite sur une
capture VHS, presque tout dans NNEDI3. On obtient les octets de znedi3 sur tout processeur
Intel x86-64 ; sur AMD aussi, à la table de `rcpps` près, propre au fabricant. Sur ARM, qui n'a
pas ces instructions, le port refait par le calcul la réponse d'un processeur Intel, et rend
les mêmes octets : un Mac à puce M5 Pro l'a confirmé sur 388 rendus, qui couvrent tous les
préréglages et 81 réglages. Avec la commande conseillée pour une cassette, il en sort près de
1 400 images par seconde, contre 86 sur le PC du projet. [`arm.md`](arm.md) raconte ce travail ;
l'arithmétique est dans [`znedi3-port.md`](znedi3-port.md).

Le reste du calcul est écrit en Rust ordinaire, que le compilateur vectorise. Ses boucles
chaudes (différences et sommes d'images, bob, filtres 3x3, redimensionnements de zimg,
entrelacement de la chroma) existent en deux exemplaires compilés du même code : la version de
base, en SSE2, et une version AVX2, choisie à l'exécution si le processeur l'a (module `simd`,
sur le modèle de l'attribut `target_clones` de GCC). Rust ne contracte jamais a·b + c en FMA et
ne réassocie pas les sommes flottantes : les deux exemplaires rendent les mêmes octets, ce que
confirme une vidéo traitée par les chemins de base, et un processeur sans AVX2 n'y perd que de
la vitesse.

En 32 bits, sous Windows, ce sont les mêmes noyaux et les mêmes octets : on l'a vérifié contre la
version de 64 bits avec tous les réglages de `tools/cases`, 456 en tout, sur 8, 10 et 16 bits. Un
seul noyau s'écrit autrement, la somme des produits de NNEDI3, faute de registres :
[`greffons.md`](greffons.md#en-32-bits) dit pourquoi, et ce qu'il en coûte.

Au-delà de 8 bits, un pixel occupe deux octets, et ce sont d'autres instructions qui en font la
somme ou la différence. Les étapes les plus lourdes ont donc leurs noyaux pour lui aussi, en AVX2
et en NEON : NNEDI3, la recherche de MAnalyse, et la superposition des blocs de MDegrain et de
MCompensate. Les autres passent par le Rust ordinaire, celui qui sert de référence aux tests, et
que le compilateur vectorise.

Une machine qui a AVX2 et FMA ne peut pas prouver seule que ses chemins de base s'en passent.
Intel SDE, un émulateur qui imite le processeur qu'on lui nomme et arrête le programme à la
première instruction que ce processeur n'aurait pas, l'a vérifié : sous un Pentium 4 (SSE3, ni
AVX ni FMA), 68 cas, dont tous les préréglages, EEDI3, sept modes de DCT et toutes les tailles
de bloc, rendent les octets de la référence, comme 10 cas sous un Sandy Bridge (AVX sans AVX2).
La méthode est décrite dans [`pipeline-qtgmc.md`](pipeline-qtgmc.md).

EEDI3 va plus loin que son greffon. EEDI3m choisit à l'exécution entre ses versions C, SSE4 et
AVX2, qui ne rendent pas toutes les mêmes images. Le port reproduit la version AVX2, celle de
la machine de référence, sur tout matériel : l'instruction FMA si le processeur l'a, le même
arrondi par logiciel sinon. Son calcul est mené autrement que dans le greffon ; un test le
confronte, sur des lignes tirées au hasard, au calcul direct de celui-ci. Le détail est dans
[`eedi3-port.md`](eedi3-port.md).
