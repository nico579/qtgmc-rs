# Ce qui manque au port, et ce qu'il fait autrement

Un portage se juge à une question simple : rend-il ce que rend l'original ? Encore
faut-il dire lequel. -Vit- a publié QTGMC en 2010 pour AviSynth, d'après le
TempGaussMC de Didée ; HolyWu l'a transcrit pour VapourSynth dans havsfunc, et c'est
la révision 33 de havsfunc que ce port suit, octet pour octet. Il y a donc deux
comparaisons à faire. L'une se mesure : on met les deux sorties côte à côte. L'autre
se lit : ce que la transcription de HolyWu avait déjà laissé en chemin, aucune mesure
contre havsfunc ne peut le montrer.

## Comment on a cherché

Le banc `tools/compare_havsfunc.py` vérifie les réglages auxquels on a pensé. Or un
trou est justement ce à quoi l'on n'a pas pensé : une liste écrite à la main ne le
trouvera pas mieux que la tête qui l'a écrite. `tools/fuzz_havsfunc.py` tire donc au
sort de petites vidéos (la taille, le format, l'ordre des trames, le nombre d'images,
une coupe au milieu) et des réglages, parfois mauvais, puis compare les deux sorties.
William McKeeman a donné un nom à cette méthode en 1998, le *differential testing*, et
l'a employée à éprouver des compilateurs : deux programmes qui prétendent faire la même
chose se servent de juge l'un à l'autre, et le hasard, qui n'a pas d'idées reçues, pose
les questions.

Il en a posé de bonnes. La cassette mesure 688 pixels de large une fois recadrée ;
toutes les vérifications s'étaient donc faites sur des largeurs multiples de quatre. À
718 ou 702 pixels en 4:2:0 ou en 4:2:2, avec les réglages par défaut, le port rendait
près du bord droit quelques vecteurs qui n'étaient pas ceux de MVTools. MVTools réduit
l'image de moitié *avant* d'en prolonger les bords ; quand la moitié ne tombe pas
juste, la dernière colonne se mélange au noir du tampon, et le port, lui, la mélangeait
au bord prolongé. C'était plus raisonnable, et c'était faux.

Les autres défauts trouvés, tous corrigés :

- une vidéo d'une seule rangée de blocs (40 lignes avec des blocs de 32) prenait une
  mauvaise fenêtre de recouvrement ;
- les deux premiers filtres au demi-pixel de MSuper, `SubPelInterp` 0 et 1,
  manquaient ; aucun préréglage ne les emploie ;
- certains réglages que MVTools refuse faisaient paniquer le port, ou passaient sans
  rien dire : blocs de taille impossible, recouvrement trop grand ou impair, bloc plus
  grand que l'image, `SLMode=5`, hauteur dont la chroma ne se partage pas entre deux
  trames ;
- `Border=True` prolongeait toute image ligne par ligne ; quand la source la dit
  entrelacée, il faut le faire trame par trame ;
- `EdiExt` et `opencl=True` étaient acceptés, puis ignorés. L'un et l'autre font maintenant
  ce qu'ils promettent.

Sur le programme corrigé, 4 200 tirages nouveaux ont donné 3 007 sorties identiques et 652
refus communs. 480 cas étaient mis de côté d'avance, parce que la référence y lit une
mémoire jamais écrite ou y divise par zéro, et 57 fois le port a traité une vidéo que
VapourSynth refuse ; on y revient plus bas. Quatre fois, c'est VapourSynth qui s'est arrêté
net, chaque fois avec un réglage qui passe par `mv.Mask`. D'écart, aucun. Le débruitage,
tiré à part sur 250 cas, n'en montre pas davantage.

Restait la vérification la plus simple, celle des noms. La fonction de havsfunc r33 a 89
paramètres ; le port les connaît tous, et s'arrête sur un nom qu'il ne connaît pas. Le script
d'AviSynth en a quelques-uns de plus : `EdiThreads` et `DftThreads`, des nombres de fils, que le
port accepte et laisse de côté ; `GlobalNames` et `PrevGlobals`, par quoi plusieurs appels d'un même
script se partagent leurs vecteurs ; cinq anciens noms, qui ne font que donner le nouveau ; et ceux
qu'on y a ajoutés depuis, dont on parle à la fin.

## Ce qui n'est pas porté

Le port s'arrête alors avec un message qui nomme ce qui manque.

- **`NoiseDeint='generate'`**, qui donne aux lignes manquantes un bruit inventé. C'est le
  défaut de `NoisePreset='Slower'`. havsfunc demande ce bruit au greffon AddGrain sans lui
  donner de graine, et AddGrain prend alors l'heure : deux lancements de havsfunc ne se
  ressemblent pas, et il n'y a pas d'octets à reproduire. `NoiseDeint=bob`, celui de
  `NoisePreset='Slow'`, est porté.
- **`Denoiser='knlmeanscl'`**, un débruiteur fait pour la carte graphique, que -Vit-
  n'avait pas.
- **Le 4:1:1**, celui du DV NTSC. MVTools le refuse aussi : havsfunc ne le traite pas
  davantage. Quand le programme ouvre la vidéo lui-même, il la fait convertir en 4:2:2 par
  ffmpeg, ce qui ne touche que les colonnes et ne mêle donc pas les trames. Dans un tube,
  c'est à celui qui le pose d'y penser (`ffmpeg ... -pix_fmt yuv422p`).

## Ce que le port fait autrement, exprès

Quand havsfunc plante, ou lit une mémoire que personne n'a écrite, il n'y a rien à
reproduire. Le port rend alors ce que le filtre voulait faire :

- deux rangées de blocs, comme 96 lignes avec `BlockSize=64` : MVTools divise par le
  nombre de rangées moins deux, donc par zéro, et ferme VapourSynth ;
- `Overlap=0` avec `SLMode` 2 ou 4 : MCompensate n'écrit que la première ligne de
  chaque bloc (voir [`verification.md`](verification.md)) ;
- `ProgSADMask` ou `ShutterBlur` sur une largeur multiple de 32 : sous la dernière
  rangée de blocs, `mv.Mask` recopie ses lignes d'un seul `memcpy` dont la source et la
  destination se chevauchent ; la première est bonne, les autres sont ce qui traînait
  en mémoire ;
- les premières colonnes de FFT3DFilter R2, qui dépendent de l'image calculée juste
  avant (voir [`debruiteurs.md`](debruiteurs.md)) ;
- dfttest sur un plan de 13 pixels ou moins, en largeur ou en hauteur : la marge est plus
  large que l'image, et le reflet y lit des pixels que personne n'a encore écrits ;
- une vidéo d'une seule image, que havsfunc refuse, et `SrchClipPP=1` sur une chroma de
  largeur impaire, que son redimensionneur n'accepte pas.

Il refuse en revanche quatre réglages dont havsfunc ne se sort pas : `ThSCD1=0`, par quoi
MVTools divise ; un `ChromaEdi` inconnu, qui lui fait rendre une chroma jamais écrite ; un
`alpha`, un `beta` ou un `gamma` infini, ou qui ne soit pas un nombre, avec quoi EEDI3 compare
des coûts qui n'en sont plus ; et un `NoiseTR` négatif, que Python prend pour un rang compté
depuis la fin de la liste, si bien que -1, qui voudrait dire moins que rien, donne au
débruiteur la plus longue des fenêtres.

Une différence tient à la marque d'entrelacement. Sous VapourSynth, chaque image dit si
elle est entrelacée, et dans quel ordre ; znedi3 croit cette marque plutôt que `TFF`, et
`InputType=3` sur des images marquées entrelacées devient sans le dire `InputType=2`. Le
redimensionneur aussi la croit : avec `SrchClipPP=1`, il réduit trame par trame une image
qu'on lui a dite progressive.
Dans le port, comme dans le QTGMC d'AviSynth, le réglage l'emporte : `TFF` donné est
obéi, et une entrée d'`InputType` 1 à 3 est tenue pour progressive.

Une autre tient à la carte graphique. Avec `opencl=True`, havsfunc change de greffons :
NNEDI3CL et EEDI3CL y remplacent znedi3 et EEDI3m, et rien ne dit que leurs octets soient les
mêmes. Le port, lui, ne change que d'exécutant. La carte y refait les calculs de znedi3 au bit
près, et la sortie est celle qu'on aurait eue sans elle ; EEDI3 reste au processeur. Le travail
est raconté dans [`carte-graphique.md`](carte-graphique.md).

La dernière ne concerne que [le greffon](greffons.md), dans VapourSynth et AviSynth+, où chaque
image porte sa durée. QTGMC en rend d'ordinaire deux pour une, et havsfunc, comme le script
d'AviSynth, leur laisse celle de la source ; le greffon la partage entre elles. Cela ne compte que
pour une vidéo à cadence variable.

## Au-delà de 8 bits

Une vidéo de 8 bits connaît 256 clartés. Avec 10 bits il y en a 1 024, et chaque niveau d'autrefois
en vaut quatre ; avec 16 bits, il en vaut 256. QTGMC fut écrit pour des octets, et ses formules sont
pleines de nombres qui comptent des niveaux. Pour qu'elles servent ailleurs, il faut les convertir.
havsfunc s'en charge, et se trompe en quatre endroits ; znedi3, en un cinquième. Là, le port ne les
suit pas.

La première erreur est la plus instructive. La réparation, `QTGMC_KeepOnlyBobShimmerFixes`, décide
si ce qu'une moyenne a changé guérit un scintillement ou abîme un mouvement. Elle range les
différences autour d'un milieu, 128, et les compare à 129 et à 127. Entre nombres entiers, c'est une
question, et une seule : de quel côté du milieu est-on ? Avec 16 bits, le milieu est à 32 768, et la
question s'écrit avec 32 769 et 32 767. Mais havsfunc prend ces deux nombres pour des grandeurs, et
les agrandit comme les autres, jusqu'à 33 153 et 32 639. Une différence de moins de 385 d'un côté,
ou de 129 de l'autre, n'est alors plus examinée : on rend à l'image tout ce que la moyenne lui avait
ôté. Comme cela arrive plus souvent d'un côté que de l'autre, elle s'éclaircit un peu.

Les quatre autres se disent plus vite :

- `scale()`, qui convertit les seuils, les multiplie par 257 avec 16 bits, quand un niveau
  d'autrefois en vaut 256. Elle étire l'échelle du noir jusqu'au blanc ; mais un seuil se compare à
  une différence, et le blanc n'y est pour rien.
- FFT3DFilter tronque ses résultats au lieu de les arrondir, et le script rend à l'image le
  demi-niveau qu'elle y perd en moyenne. C'est un demi-niveau de la vidéo traitée ; havsfunc rend un
  demi-niveau de 8 bits.
- Le même filtre compte la force du bruit, `Sigma`, en niveaux de la vidéo traitée, et havsfunc lui
  passe le même nombre à toutes les profondeurs. Avec 16 bits, `Sigma=2` ne retire presque plus
  rien : sur le match de football, 0,002 niveau d'autrefois en moyenne, au lieu de 0,85.
- znedi3 arrête ses pixels à 65 535, même quand la vidéo n'a que 10 bits et que le blanc y est à
  1 023. Des rayures noires et blanches lui font rendre 1 141, plus blanc que le blanc.

Il fallait donc un autre juge que havsfunc. C'est havsfunc encore, corrigé en ces endroits et nulle
part ailleurs (`tools/compare_havsfunc.py --bits 16`), et [ses octets sont ceux du
port](verification.md#au-delà-de-8-bits). Restait à juger le juge. Un film de 8 bits, porté à 16,
doit sortir de QTGMC aussi clair que s'il en était resté à 8. Voici de combien les deux sorties
diffèrent en moyenne, en niveaux de 8 bits :

| | Luma | Chroma |
|---|---|---|
| Slower, r33 tel quel | +0,14 | +0,26 |
| Slower, r33 corrigé | +0,01 | +0,11 |
| le bruit ôté puis rendu, r33 tel quel | -0,28 | +0,26 |
| le bruit ôté puis rendu, r33 corrigé | +0,03 | +0,11 |

(Trente images du match de football de [nos mesures](verification.md#la-vitesse). Le bruit :
`Denoiser=fft3df NoiseProcess=2 GrainRestore=0.5 NoiseRestore=0.5`.)

L'avertissement est venu d'orchid, sur le [forum de
doom9](https://forum.doom9.org/showthread.php?t=187275), en décembre 2026 ; vs-jetpack avait déjà
redressé ses seuils. Nous avons d'abord mal corrigé la première erreur, en prenant pour seuil un
niveau d'autrefois entier, 256 de part et d'autre du milieu. vs-jetpack, lui, ne regarde que le
signe de la différence. La mesure lui a donné raison : avec 32 769 et 32 767, la sortie se rapproche
de celle de 8 bits, de 0,4 à 0,7 dB sur la luma et de 0,9 à 2,4 sur la chroma, selon le préréglage.

En reste-t-il d'autres ? On nous l'a demandé sur le même forum. Le tableau ne regarde que l'image
finale, avec deux jeux de réglages. On a donc refait la comparaison à chaque étape du calcul, avec
vingt-cinq jeux de réglages, en multipliant par 256 les pixels du film de 8 bits. Tout concorde,
aux arrondis près. Un essai plus court, dans le même esprit, [voyage avec le
code](verification.md#au-delà-de-8-bits).

Trois choses restent sans juge. `mv.Mask` refuse plus de 8 bits : ce qui passe par lui,
`ProgSADMask` et `SBlurLimit`, ne peut se comparer, et le port y calcule comme sur 8 bits, à
l'échelle près. havsfunc refuse les vidéos de 14 bits, que fmtconv ne sait pas écrire : le port les
traite comme celles de 12 ou de 16. Et `ShowSettings` écrit `SOvs` comme on l'a donné, en niveaux de
8 bits, quand havsfunc écrit le nombre qu'il en a tiré.

## Ce que havsfunc avait déjà changé

Comparer le port à havsfunc ne dira jamais ce que havsfunc avait changé lui-même. Il a donc
fallu lire : d'un côté le script de -Vit-, dans sa version 3.33 du 9 mai 2012, celle dont la
transcription se réclame, et qu'on trouve encore
[à son adresse d'origine](http://www.spirton.com/uploads/QTGMC/QTGMC-3.33.avsi) ; de l'autre
havsfunc r33, ligne à ligne. Les tableaux de préréglages sont les mêmes, à deux cases près, et
presque toute la chaîne se répond mot pour mot. Restent sept différences. Une huitième se cache
dans un greffon, et il a fallu [exécuter l'original](#loriginal-exécuté) pour la voir. Le port les
suit toutes, puisque son modèle est r33 ; une option défait la première.

Lire ne dit pas ce qu'une différence pèse. On a donc remis dans havsfunc les pièces de
l'original, une à une (`tools/havsfunc_original.py`), et regardé ce qui bougeait : sur huit
scènes de synthèse, dont on connaît la vérité, puis sur trois passages de la cassette, de
trois secondes chacun, où l'on peut seulement dire de combien l'image change.

| Pièce remise | Vérité, bruit 2 | Vérité, bruit 5 | Cassette, commande conseillée | Cassette, défauts |
|---|---|---|---|---|
| l'arrêt aux coupes | -0,18 dB | -0,14 dB | 0,01 % | 0 |
| l'image de recherche sans étirement | +0,01 dB | +0,05 dB | 0,7 % | 13 % |
| la marge de 8 pixels | 0 | 0 | 0,01 % | 0 |
| la moyenne de neuf points | -0,01 dB | 0 | 0,6 % | 2 % |
| le neuvième voisin du flou | 0 | +0,02 dB | 0,6 % | 3 % |
| toutes ensemble | -0,15 dB | -0,14 dB | 1,1 % | 13 % |

(Slower. Vérité : ce que la fidélité de la luma gagne ou perd, en moyenne. Cassette : la
part des points qui changent de plus de quatre niveaux ; la commande conseillée est
`ThSCD1=300 ChromaMotion=False`.)

Revenir à l'original n'améliorerait donc pas l'image. Mais un nombre du tableau étonne, ces
13 % de la cassette avec les réglages par défaut. Il a sa raison, et elle est instructive ;
on la trouvera sous « L'étirement des clartés ».

### La coupe

Pour chercher le mouvement, QTGMC commence par moyenner chaque image avec ses voisines,
une ou deux de chaque côté. À un changement de plan, cette moyenne n'a plus de sens : elle
mêle deux scènes. Le script d'AviSynth l'arrêtait là (`TemporalSoften(…, 28, 2)`, où 28
est la différence de clarté qui fait une coupe). havsfunc croit le demander encore, par
`scenechange=28/255` ; mais le filtre attend là un oui ou un non, sous la forme d'un
entier, et 28/255 devient 0, c'est-à-dire non. HolyWu a vu l'effet en novembre 2021, après
r33, et a changé de filtre ; en mai 2022 havsfunc est revenu au premier, et sa version de
juin 2024 lui passe toujours 28/255. Le port, qui reproduit r33, ne s'arrête pas non plus.

Ce que cela coûte se mesure. Mettons bout à bout deux scènes de synthèse dont on connaît
la vérité, un panoramique puis des objets qui se croisent, et comparons havsfunc tel
quel à havsfunc dont on a rétabli la coupe. Voici la fidélité à la vérité, en décibels,
autour du changement de plan :

| | 2 avant | 1 avant | 1 après | 2 après | 3 après |
|---|---|---|---|---|---|
| Slower, r33 | 29,7 | 25,8 | 25,9 | 29,2 | 29,3 |
| Slower, coupe rétablie | 30,8 | 28,9 | 28,6 | 30,3 | 28,4 |
| Faster, r33 | 29,3 | 25,7 | 25,9 | 28,8 | 29,9 |
| Faster, coupe rétablie | 29,3 | 28,3 | 28,5 | 28,8 | 29,9 |

Les deux images qui encadrent la coupe perdent près de trois décibels. Elles ne gardent
aucune trace de l'autre scène : le mélange brouille la recherche au point que MDegrain
écarte toutes leurs voisines, et elles sortent comme NNEDI3 les a faites, sans lissage.
C'est donc un défaut réel, bref, et sans dommage durable. Sur la cassette, où l'image
change d'un coup cinquante-sept fois en vingt-trois minutes, il touche un peu plus de cent
images sur 70 852. Une vidéo montée, où le plan change toutes les quelques secondes, le
verrait davantage.

L'option `--scene-cuts` rend à ce 28 ce qu'il demandait. Elle est éteinte par défaut, parce
que le port promet les octets de r33. Allumée, elle donne ceux d'une r33 dont on n'a
corrigé que cet argument : 1 500 tirages au sort avec un changement de plan n'y ont pas
montré d'écart.

Faut-il alors l'allumer toujours ? Non, et c'est la caméra qui tremble, l'une des huit
scènes, qui nous l'apprend. Le filtre ne sait pas ce qu'est un plan. Il mesure de combien
la clarté change, en moyenne, d'une trame à la suivante ; or une secousse un peu forte, sur
une image contrastée, la change autant qu'une coupe. Treize fois sur cinquante-neuf, la
moyenne s'arrête ainsi au milieu du plan, le clignotement passe dans l'image de recherche,
et Slower y perd 1,5 dB, Faster 0,4 ; c'est de là que vient toute la perte du tableau. Sur la
cassette, le seuil est franchi 198 fois : 73 fois à une rupture, 125 fois dans un mouvement
de caméra. L'option convient donc aux vidéos montées et posément filmées. Pour une caméra
tenue à la main, mieux vaut la laisser éteinte, et ne pas regretter l'original.

### L'étirement des clartés

Avant de chercher le mouvement, havsfunc étale les clartés de l'image de recherche : ce qui
allait de 16 à 235 va désormais de 0 à 255. Le script de -Vit- ne le fait pas. HolyWu l'a
ajouté dans la quatorzième révision de havsfunc. La version d'AviSynth entretenue par
real.finder l'a reçu aussi, en 2016, comme une option, puis l'a éteinte par défaut « pour
qu'elle se comporte comme le QTGMC 3.33 de -Vit- ».

L'idée paraît sans danger : on grossit l'image avant de la mesurer, et l'on y voit mieux.
Mais on n'a pas grossi la règle. Quand les clartés sont multipliées par 256/219, toutes les
différences croissent de 17 %, et les seuils auxquels on les compare ont gardé leur ancien
nombre. Un `ThSCD1=180` de havsfunc vaut 154 dans l'unité de l'original : le même réglage,
écrit de la même façon, est devenu plus sévère envers tout ce qui bouge ou qui grésille. Ce
180 n'était pourtant pas pris au hasard. Didée adoucissait exprès les contours de l'image de
recherche, pour que leurs écarts restent sous les seuils, et c'est sur cette image qu'il avait
réglé le nombre, en juin 2008 ; l'étirement regrossit ce que le flou avait réduit.

Sur les scènes de synthèse, peu bruitées, on ne le remarque guère. La cassette, elle, vit
près du seuil : son bruit place une image ordinaire à mi-chemin du déclenchement
(`docs/pipeline-qtgmc.md`, « La détection de changement de scène, sur la cassette »). On y a
recompté, sur les mêmes cinq minutes, les comparaisons que MVTools prend à tort pour des
changements de scène :

| ThSCD1 | une trame d'écart, r33 | sans étirement | deux trames d'écart, r33 | sans étirement |
|---|---|---|---|---|
| 180 (défaut) | 7,9 % | 1,3 % | 20,3 % | 5,5 % |
| 200 | 2,2 % | 0,2 % | 7,8 % | 2,2 % |
| 250 | 0,1 % | 0 | 1,0 % | 0,3 % |
| 300 | 0 | 0 | 0,2 % | 0,05 % |

Les vrais changements sont vus des deux côtés. Une bonne part de ce qu'on reprochait à la
cassette venait donc de havsfunc, et voilà d'où sortent les 13 % : là où une fausse coupe est
déclarée, le lissage s'interrompt, et l'image n'est plus la même. Relever le seuil règle
l'affaire. Sur six secondes prises à 5:00, l'énergie des détails fins saute en moyenne de
5,2 % d'une image à la suivante avec les défauts de r33, de 4,4 % avec ceux de l'original ;
avec la commande conseillée, elle ne varie plus que de 1,3 % dans les deux cas.

Qui veut la sévérité de l'original, sans rien changer au programme, multiplie les seuils par
le même facteur : `ThSCD1=210 ThSAD1=748 ThSAD2=299 LSAD=468 Lambda=468`, pour les blocs de
16 pixels des préréglages de Placebo à Fast (`Lambda=1870` pour ceux de 32). La sortie s'en
rapproche alors, 47 dB au lieu de 40 sur le même passage, sans lui être égale, parce que
l'étirement arrondit et qu'il confond en un seul blanc tout ce qui dépasse 235.

### Les plus petites

**La marge.** MSuper entoure l'image d'une bordure, pour qu'un bloc puisse chercher un peu
au-delà du cadre. L'original lui donne 8 pixels, ou ce qu'il faut pour que les blocs couvrent
l'image ; havsfunc lui donne un bloc entier, 16 ou 32. Sur la cassette, plus de 99 points sur
100 n'en sont pas changés d'un niveau.

**La moyenne de neuf points.** Les réparations (`Rep0`, `Rep1`, `Rep2`) rétrécissent puis
regonflent une différence d'images. L'original compare chaque point à la moyenne des neuf qui
l'entourent, lui compris ; havsfunc prend `std.Inflate` et `std.Deflate`, qui moyennent les
huit voisins. -Vit- jugeait la différence « petite », et songeait à faire de même.

**Le `Lambda` de ShutterBlur.** Les modes 2 et 3 affinent les vecteurs sur des blocs plus
petits. L'original calcule pour eux un `Lambda` réduit, puis passe l'ancien, par étourderie
sans doute ; havsfunc passe le nouveau. Quand on demande ces modes, une image sur douze en est
changée dans la scène qui tremble.

**Le flou 3x3.** L'original prend un mode rapide de RemoveGrain, le 12, ou le 11 avec
`Precise` ; havsfunc fait la convolution exacte. La différence est d'arrondi, sauf au bord de
l'image, que RemoveGrain recopie.

**Le neuvième voisin.** Pour flouter l'image de recherche, l'original pèse chaque point avec ses
voisins, jusqu'à quatre pixels de chaque côté, selon une cloche de Gauss très étalée : le
quatrième compte encore pour un neuvième du centre. havsfunc confie ce flou à fmtconv, qui ne
prend jamais que huit points, et perd donc, d'un seul côté, le dernier. L'image de recherche en
est décalée d'un dixième de pixel ; mais toutes le sont pareillement, et le mouvement, qui se lit
de l'une à l'autre, n'en sait rien.

### Les interpolateurs d'avant NNEDI3

Le script d'AviSynth sait partir de Yadif, de TDeint, d'EEDI2 ou des premiers NNEDI ;
son préréglage Ultra Fast prend Yadif, borné par un doublement simple, et `SourceMatch`, dans
ses réglages les plus rapides, Yadif ou TDeint. De là viennent les deux cases différentes des
tableaux. havsfunc r33 ne connaît que `NNEDI3`, `EEDI3`, `EEDI3+NNEDI3` et `Bob`, met NNEDI3 à
la place des anciens, et donne Bob sans avertir à qui écrit un autre nom. Le port fait de même.
Le script lui-même ne se servait des anciens que pour aller vite ; partout ailleurs il prenait
NNEDI3.

### L'original, exécuté

On avait comparé deux scripts. Les greffons qu'ils appellent, MVTools, RemoveGrain, MaskTools,
NNEDI3, ont été récrits eux aussi pour VapourSynth, et de cela la lecture ne dit rien. Il fallait
exécuter le script de -Vit-. Quatorze ans après, il tourne tel quel sous AviSynth+ 3.7.6, avec les
greffons d'aujourd'hui ; ceux de 2012, on ne les a pas essayés. On a mis ses images en face de
celles du port, puis de celles de havsfunc à qui l'on avait rendu les pièces de l'original, sur
quarante images du match de football qui sert à [mesurer la vitesse](verification.md#la-vitesse).
Voici de combien leurs luma se ressemblent, en décibels. À 48 dB, deux images diffèrent d'un niveau
sur 255, en moyenne quadratique ; quand l'écart double, on perd 6 dB.

| Réglages | l'original et le port | l'original et havsfunc, pièces remises |
|---|---|---|
| `Preset=Draft` | 58,9 | 66,2 |
| `Preset=Draft TR0=2 Rep0=4` | 42,3 | 61,2 |
| `Preset=Draft SrchClipPP=3` | 49,2 | 56,6 |
| `Preset=Faster` | 49,4 | 50,2 |
| `Preset=Slower` | 45,5 | 45,9 |

Dit plus simplement, un point de l'original et le même point du port s'écartent en moyenne de 0,05
niveau en Draft, de 0,4 en Faster et de 0,8 en Slower, où un point sur deux est exactement le même.

Les trois premières lignes disent que la lecture était bonne : là où une pièce pèse, la remettre
ramène havsfunc à l'original, et il ne reste que de l'arrondi. La troisième a pourtant résisté.
Avec les pièces que l'on connaissait, elle s'arrêtait à 53,6, sans raison visible. C'est en montrant
aux deux ateliers une simple ligne blanche sur fond noir qu'on a vu le flou de l'un s'étaler sur neuf
points, et celui de l'autre sur huit.

Dans les deux dernières, remettre les pièces ne change presque rien, et il manque encore un niveau.
C'est que les arrondis se suivent et s'amplifient. AviSynth revient à 8 bits entre les deux passes
d'un redimensionnement, VapourSynth garde ses décimales jusqu'au bout ; les deux NNEDI3 ne
s'accordent qu'à 56,7 dB. L'image de recherche diffère donc ici ou là d'un niveau. Or elle est
floue, beaucoup de blocs s'y valent, et ce niveau suffit pour que la recherche préfère l'un à
l'autre ; la moyenne se fait ensuite avec d'autres points, tout aussi bons. On l'a vérifié dans
havsfunc seul : qu'on change d'un niveau, au hasard, un point sur cinq de son image de recherche,
et sa sortie s'écarte d'elle-même à 48,0 dB en Slower, à 53,4 en Faster.

On a passé ainsi une soixantaine de réglages en revue, tous les préréglages et les principales
options, le débruitage excepté, sans en trouver un que ces raisons n'expliquent. L'un d'eux a même
départagé le port et havsfunc : en `InputType=3`, sur une vidéo marquée entrelacée, l'original est
du côté du port, à 42,7 dB, et à 24,8 de havsfunc.

Lequel des deux est le plus fidèle ? Pour une fois, on le sait. Le match est filmé à soixante images
pleines par seconde, c'est nous qui l'avons entrelacé, et la vérité est donc connue. Dans les huit
préréglages essayés, l'original et le port s'en approchent autant l'un que l'autre, à trois
centièmes de décibel près. Ils ne rendent pas les mêmes octets, et aucun des deux n'a tort.

## Ce qui est venu après

D'autres ont continué QTGMC depuis r33 : havsfunc lui-même jusqu'en 2024, le script
d'AviSynth entretenu par real.finder, vs-jetpack. On y trouve un affinage du mouvement
(`RefineMotion`), d'autres débruiteurs (BM3D), des rayons temporels plus longs, BWDIF, un
réglage pour le dessin animé (`Tuning="Animation"`). Ce ne sont pas des manques du port, dont
le modèle est r33, mais ce sont des idées où puiser.

Les auteurs de vs-jetpack, qui ont tout récrit, ont dressé [la liste de ce qu'ils ont
changé](https://gist.github.com/emotion3459/d1c4198d74a257fc8d096fea6e1aa92c). Beaucoup y sont des
choix : un affûtage d'une autre sorte, d'autres réglages par défaut. Quelques-uns sont des
corrections : les échelles au-delà de 8 bits, dont on a parlé, et deux erreurs de raisonnement, que
nous avons retrouvées l'une et l'autre dans le script de -Vit- lui-même. `Sbb=3` retouche l'affûtage
avant et après sa limitation ; quand `SLMode` vaut 0, 3 ou 4, il n'y a rien entre les deux, et la
même retouche passe deux fois de suite. Et `SLRad`, au-dessus de 1, saute des images : la limitation
regarde celles qui sont à une et à trois de distance, jamais celles qui sont à deux. La
documentation de -Vit- n'admettait d'ailleurs que 0, 1 et 3.

Le port garde les deux, parce qu'il promet les images de r33. Tout programme a ses défauts, celui-ci
comme les autres. Nous avons préféré partir d'une version que des années d'usage ont éprouvée, et
dont chacun peut vérifier que nous rendons les octets, plutôt que d'en faire une meilleure à notre
idée, que personne n'aurait pu contrôler.

Qu'y perd-on ? Rien que nous ayons su mesurer. Le match de football de [nos
mesures](verification.md#la-vitesse) fut filmé à 60 images par seconde, avant qu'on ne l'entrelace :
nous en avons donc les images vraies, et nous pouvons voir si une correction en rapproche. Faites
l'une après l'autre dans havsfunc, ces deux-là en éloignent, de 0,2 à 0,3 dB pour `SLRad`, et
jusqu'à 0,5 dB pour `Sbb`. C'est d'abord qu'elles laissent passer un peu plus d'affûtage, et qu'une
image plus nette s'écarte plus vite de l'original. Mais quand on règle `Sharpness` pour comparer à
netteté égale, elles perdent encore de 0,1 à 0,3 dB. Un film ne fait pas une loi ; sur celui-là, du
moins, l'image n'a rien à gagner à leur correction.
