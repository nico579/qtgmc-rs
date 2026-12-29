# La carte graphique

Avec `opencl=True`, qtgmc confie une part de son calcul à la puce graphique, et rend les mêmes
octets. Cette page dit quelle part, et pourquoi celle-là ; comment on s'assure que les octets sont
bien les mêmes ; ce qu'on y gagne ; enfin ce que nous avons essayé pour rien.

## Deux façons de calculer

Un processeur est un petit nombre d'ouvriers rapides, à qui l'on peut confier un travail où chaque
geste dépend du précédent. Une puce graphique est une foule d'ouvriers lents, qui font tous le même
geste au même moment. Elle est sans rivale quand on a la même question à poser à cent mille pixels
qui ne se doivent rien ; elle ne sert à rien quand chaque réponse attend celle d'avant.

QTGMC contient les deux sortes de travail. [NNEDI3](znedi3-port.md), qui devine les lignes absentes,
est de la première. Un petit réseau, le trieur, dit de chaque pixel si une simple courbe suffit ;
sinon, un grand réseau le devine d'après les 96 pixels qui l'entourent, et cela demande 6 144
multiplications, chacune suivie d'une addition. Aucun pixel n'a besoin de connaître la réponse de
son voisin. Sur le match de football de nos [mesures](verification.md#la-vitesse), un pixel absent
sur six est à deviner. Cela fait 320 millions d'opérations par image, et les deux cinquièmes du
temps.

Le trieur, lui, semblait fait pour gêner la puce : la foule n'aime pas que l'un travaille pendant
que son voisin attend. SEt, qui a mis le premier NNEDI3 sur une carte graphique, en 2013, l'avait
laissé de côté pour cette raison, et faisait deviner tous les pixels. On peut le garder en procédant
en deux temps. Le trieur passe partout, et inscrit sur une liste les pixels difficiles ; puis la
foule se partage la liste, où il n'y a plus que du travail.

La recherche du mouvement est de la seconde sorte. Chaque bloc regarde d'abord où sont allés ses
voisins, qu'on vient de traiter, puis s'écarte de proche en proche tant qu'il y gagne. Le deuxième
essai dépend du premier, et le deuxième bloc du premier bloc.

Le partage se fait donc tout seul : la puce prend NNEDI3, le processeur garde le reste, et les deux
travaillent en même temps, chacun sur d'autres images.

## Les mêmes octets

Il ne suffisait pas de traduire les formules. Le port refait znedi3 au bit près, avec ses arrondis,
et même avec ses approximations ; la puce devait en faire autant. OpenCL, la norme par laquelle on
lui parle, y aide : elle dit avec quelle exactitude chaque opération se calcule. Additions et
multiplications sont arrondies au plus proche, comme chez le processeur, et l'on n'emploie pas une
puce qui n'a pas la multiplication-addition en un seul arrondi. Restaient trois difficultés.

La première vient du processeur. znedi3 lui demande des inverses *approchés*, que `rcpps` et
`rsqrtps` rendent en quelques cycles, et chaque fabricant a les siens. La puce doit donc se tromper
comme lui, quel qu'il soit. Nous lui avions d'abord appris la règle d'Intel ; il aurait fallu
trouver celle d'AMD. Il était plus simple de poser la question au processeur lui-même. Chez l'un
comme chez l'autre, la réponse ne dépend que des douze premiers bits de la mantisse, puis suit
l'exposant : au lancement, on l'interroge donc 12 288 fois, et l'on donne à la puce la table de ses
réponses (`estimate_tables`, dans `src/simd/inverses.rs`).

La deuxième vient de la puce. znedi3 mesure le contraste de chaque fenêtre en double précision, et
beaucoup de puces, celles d'Apple et plusieurs générations d'Intel, n'ont que la simple. Mais ce
contraste est un nombre entier, divisé par un nombre entier. Pour une fenêtre de 96 pixels *v*,
c'est (96 Σv² - (Σv)²) / 96² ; et comme 96² vaut 9 fois une puissance de deux, il n'y a au fond qu'à
diviser un entier par neuf, en notant si la division tombe juste : c'est tout ce qu'il faut pour
arrondir du bon côté. Ce raccourci n'arrondit qu'une fois, là où znedi3 arrondit quatre fois ;
donne-t-il toujours le même nombre ? Nous ne l'avons pas démontré, nous l'avons vérifié. Les
fenêtres possibles sont innombrables, mais elles n'y entrent que par la somme de leurs pixels et
celle de leurs carrés, et ces couples-là se comptent : quarante-six milliards, pour les quatre
tailles de fenêtre. Ils y sont tous passés, sans une différence.

Ce raccourci ne vaut que pour les vidéos de 8 bits. Avec davantage, ces entiers ne tiennent plus
dans les nombres où la puce les range. Elle n'a donc pas de part dans une vidéo de 10 ou de 16
bits : qtgmc laisse tout au processeur, et le dit.

La troisième nous est venue d'un lecteur, dont la puce était refusée. La norme permet à une puce qui
divise de se tromper de deux unités et demie du dernier chiffre, et nous écartions toutes celles qui
n'en promettent pas davantage. C'était renvoyer les UHD 730 et 770, les Iris Xe, et bien d'autres
puces faites par Intel de 2019 à 2023, pour deux divisions par pixel. Or l'on n'a pas besoin de leur
promesse. Le quotient le plus proche se reconnaît à ce qu'il laisse le plus petit reste, et la
multiplication-addition donne ces restes sans erreur. La puce approche donc le quotient, le corrige
de ce qui lui manque, puis choisit entre lui et ses deux voisins (`divide`, dans
`src/nnedi3/kernels.cl`). Nous avions d'abord pris la méthode classique, qui raffine l'inverse à la
manière de Newton. Elle se trompe encore quand on divise une puissance de deux par un nombre dont
l'écriture binaire n'a que des uns ; celle-ci, jamais.

On ne croit pourtant pas la puce sur parole, ni son pilote. Avant de servir, elle passe un examen :
une image aussi grande qu'une vraie, faite de bords obliques et de grain, qu'elle double de son côté
pendant que le processeur la double du sien. Un pixel de différence, et l'on se passe d'elle ; le
programme le dit, et le processeur fait tout, comme sans l'option. Il en va de même si elle s'arrête
en chemin : le processeur reprend l'image qu'elle laisse, et finit seul.

Que vaut un tel examen ? Nous l'avons éprouvé en glissant dans les calculs de la puce vingt-sept
fautes, une à la fois, la plupart d'un seul arrondi, et en regardant ce que chacune changerait aux
six cents images du match. Six n'y changent rien. Quatorze se voient à l'examen. Les sept autres lui
échappent, et elles auraient changé de 6 à 30 valeurs, sur les 365 millions du film, d'un à trois
niveaux. L'examen écarte donc une puce qui calcule mal ; il ne prouve pas qu'elle calcule au bit
près. Cela, ce sont les règles d'OpenCL qui le promettent, et les
[comparaisons](#refaire-lexpérience) de films entiers qui le confirment.

Reste ce qui peut arriver en route. Quand un ordre échoue, la norme laisse le pilote poursuivre
comme si de rien n'était. Nous en avons fait échouer un, exprès, au milieu du film : le pilote a
poursuivi, et l'image est sortie fausse sans que rien ne le dise. Le programme suit donc chacun des
ordres qu'il donne, et non le dernier seulement.

## Comment on lui parle

Le programme reste un seul fichier, qui n'a rien à installer. OpenCL vient avec le pilote de la
carte, et qtgmc va l'y chercher au lancement (`src/opencl.rs`) ; s'il n'y est pas, il s'en passe.
Sous Linux, il arrive que le système ne l'installe pas de lui-même : ce sont le paquet
`ocl-icd-libopencl1`, chez Debian et Ubuntu, et celui du fabricant, comme `intel-opencl-icd`. Les
calculs de la puce, `src/nnedi3/kernels.cl`, sont livrés en clair dans le programme, et c'est le
pilote qui les compile pour elle. Il y met une seconde ou deux. Le processeur n'attend pas : il
commence le film seul, et la puce le rejoint quand elle est prête. Puisque les octets sont les
mêmes, rien ne marque l'endroit.

Un détail a compté plus que tous les autres. Dans un portable, le processeur et la puce vivent sur
les mêmes watts : ce que l'un dépense en vain manque à l'autre. Or le pilote d'Intel, quand on lui
demande d'attendre la fin d'un calcul, tourne en rond à pleine vitesse, et SEt disait déjà la même
chose de celui de NVIDIA. Le fil qui attend dort donc, et ne regarde la puce que de temps en temps.
Au bout de quelques secondes sans réponse, il se passe d'elle : nous avons vu un compilateur, celui
d'Apple pour les processeurs Intel, faire de ces calculs une boucle sans fin.

Les images voyagent par une mémoire que le système s'interdit de déplacer, et où la puce lit et
écrit d'elle-même (`Device::pinned`). C'est ce que conseille NVIDIA pour ses cartes ; sur une puce
Intel, qui partage déjà la mémoire du processeur, on y gagne encore un peu.

`device=1` choisit la seconde puce quand la machine en a plusieurs. Sans lui, qtgmc prend de
préférence une carte qui a sa propre mémoire. Les deux noms sont ceux de havsfunc, où ils
choisissaient NNEDI3CL à la place de znedi3.

La puce sait faire tous les préréglages. Elle laisse au processeur ce qui ne se rencontre qu'en
réglant NNEDI3 soi-même : les fenêtres de plus de 16 colonnes (`NNSize` 2, 3 et 6), l'ancien trieur
(`pscrn=1`), et l'absence de trieur (`pscrn=0`). Le programme le dit, et fait le film quand même.

## Quand la puce est lente

Une puce graphique n'est pas toujours un renfort. Une carte d'entrée de gamme vieille de dix ans, à
côté de huit cœurs récents, ferait surtout attendre ; et la version 0.3.0 lui confiait toutes les
images, si lente fût-elle. Nous l'avons vérifié en freinant exprès la puce du petit portable : huit
fois plus lente, elle menait le match deux fois moins vite que le processeur seul.

L'examen d'entrée sert donc aussi de chronomètre. La puce et un fil du processeur y doublent la même
image, et l'on garde de chacun le meilleur temps. Si la puce n'en fait pas au moins deux pendant que
le fil en fait une, on se passe d'elle, et le programme le dit : un fil qui l'attend ne calcule pas,
et il y perdrait ce qu'elle lui épargne. Si elle en fait six, on ne lui en laisse jamais plus de six
en main ; celui qui apporterait la septième a plus tôt fait de s'en charger. C'est ainsi que l'on
choisit sa file au marché, ou que l'on renonce à faire la queue.

Nous avions d'abord écrit une règle plus savante. Elle chronométrait chaque image en chemin et
choisissait à chacune, comme [StarPU](https://files.inria.fr/starpu/doc/html/Scheduling.html), une
bibliothèque de l'Inria, répartit les tâches d'un grand calcul. Elle demandait deux fois et demie
plus de code ; elle n'allait pas plus vite avec une bonne puce, et perdait un peu de temps avec une
mauvaise, à force de la remettre à l'essai. Nous l'avons retirée.

## Ce qu'on y gagne

Voici ce que donne un portable de 2018 (Core i3-8130U, deux cœurs, puce UHD 620), le même programme
passant tour à tour avec et sans la puce. Les films sont assez longs pour que la machine ait pris
son régime : quand elle est froide, elle force l'allure pendant quelques secondes, et les chiffres
seraient flatteurs. Le match est celui de nos autres mesures ; les deux dernières vidéos sont
personnelles, et l'on ne peut pas les donner.

| Vidéo | Réglages | Processeur seul (images/s) | Avec la puce | Rapport |
|---|---|---|---|---|
| match de football, 4:2:0 | ordinaires (`Preset=Slower`) | 52,3 | 72,4 | 1,38 |
| le même | `Preset=Medium` | 88,5 | 143,9 | 1,63 |
| le même | `Preset=Faster` | 162,9 | 238,4 | 1,46 |
| le même, en 4:2:2 | ordinaires | 42,9 | 59,4 | 1,39 |
| une cassette VHS, en 4:2:2 | `ThSCD1=300 ChromaMotion=False` | 61,7 | 84,3 | 1,37 |
| un caméscope, en 4:2:2 | ordinaires | 27,6 | 47,1 | 1,71 |

Le gain suit le nombre des pixels à deviner. Il y en a un sur huit dans la cassette, un sur six dans
le match, et plus d'un sur trois dans l'image du caméscope, qui est nette : c'est là que la puce
rend le plus de services.

On attendrait davantage. Pour une image du match, la puce fait la part de NNEDI3 en un peu plus de 4
millièmes de seconde, et le reste en demande 11 au processeur. S'ils avaient chacun leur énergie,
ils iraient de front, et une image viendrait toutes les 11 millièmes de seconde. Il en faut 14,
presque autant que s'ils travaillaient l'un après l'autre : c'est qu'ils se partagent les quinze
watts du portable.

Une carte qui a sa propre alimentation devait donc mieux faire. Nous l'avons cru, et l'essai nous a
détrompés. Voici le même match sur une station de travail portable de 2017, dont le processeur a
quatre cœurs (Xeon E3-1505M v6), et la carte sa propre mémoire (Quadro P4000, de NVIDIA) :

| Réglages | Processeur seul (images/s) | Avec la carte | Rapport |
|---|---|---|---|
| ordinaires (`Preset=Slower`) | 134,9 | 156,5 | 1,16 |
| `Preset=Medium` | 255,0 | 344,5 | 1,35 |
| `Preset=Faster` | 399,3 | 421,1 | 1,05 |

La carte n'y est pour rien. Elle fait sa part en 2,4 millièmes de seconde par image, puis elle
attend le processeur, à qui le reste en demande 6. Et ce reste ne va guère plus vite avec huit fils
qu'avec quatre : 6,0 millièmes au lieu de 6,2. C'est qu'il calcule peu et transporte beaucoup. Une
vingtaine de petites étapes, des moyennes, des flous, des comparaisons, relisent chacune des images
entières pour en écrire une nouvelle ; pour une seule image rendue, la chaîne écrit ainsi 21
millions d'octets, trente-cinq fois cette image. Or la machine n'a qu'une barrette de mémoire, dont
deux fils tirent déjà tout ce qu'elle peut donner, 17 Go par seconde. Les autres, sans doute,
attendent leur tour.

Ce n'est donc pas une carte plus grosse qu'il faudrait. C'est un reste plus léger, ou qu'on lui
confie à son tour.

## La puce sait aussi encoder

Tout cela vaut pour la chaîne seule. Or on ne garde guère des images brutes : on écrit un mp4, et
x264, l'encodeur qu'appelle ffmpeg, demande alors autant de travail que QTGMC. C'est lui aussi qu'il
faut soulager. La plupart des puces graphiques ont pour cela un circuit tout fait, qui ne prend
presque rien au processeur, et ffmpeg sait l'employer. Voici le match, sur le petit portable :

| Vers un mp4 | Images/s | Fichier |
|---|---|---|
| x264, sans la puce | 27 | 16,8 Mo |
| x264, avec `opencl=True` | 30 | 16,8 Mo |
| x264 pressé (`-preset veryfast -crf 16`), sans la puce | 38 | 20,7 Mo |
| la puce encode (`-c:v h264_qsv -q:v 22`) | 47 | 20,0 Mo |
| la puce encode, avec `opencl=True` | 62 | 20,0 Mo |

Les réglages sont choisis pour que les images se valent : [VMAF](https://github.com/Netflix/vmaf),
la mesure de Netflix, leur donne de 98,7 à 98,9 sur 100. Seul, `opencl=True` n'apporte ici que 11 %.
Avec l'encodeur de la puce, la commande va plus de deux fois plus vite :

    qtgmc video.mpg video-50p.mp4 opencl=True -- -c:v h264_qsv -q:v 22 -c:a aac

Les deux se demandent pourtant à part. `opencl=True` promet de ne rien changer aux images ;
l'encodeur de la puce, lui, écrit un autre fichier, ici plus gros d'un cinquième. Et chaque
fabricant a le sien, qui se règle à sa façon : `h264_qsv` chez Intel, `h264_nvenc` chez NVIDIA,
`h264_amf` chez AMD, `h264_videotoolbox` chez Apple. Nous n'avons mesuré que le premier. On
conseille souvent de le régler par `-global_quality` ; avec notre ffmpeg, de septembre 2026, cette
option reste sans effet, et c'est `-q:v` qu'il faut employer.

La station de travail s'en sert aussi, car son processeur loge une puce d'Intel. Vers un mp4, elle
va à 69 images par seconde avec x264, et à 80 quand la Quadro aide QTGMC ; avec `h264_qsv`, à 111,
et à 115 si la Quadro s'en mêle. L'encodeur de la Quadro, lui, a refusé de démarrer. Beaucoup de
ffmpeg compilés depuis l'été 2026 demandent à NVIDIA [un pilote 610 au
moins](https://github.com/FFmpeg/nv-codec-headers), et ceux des cartes de cette génération et des
précédentes, GTX 10 comprises, [s'arrêtent à la série
580](https://bugzilla.redhat.com/show_bug.cgi?id=2521662). Un ffmpeg plus ancien s'en contente.

## Ce qui n'a rien donné

**La recherche du mouvement.** Nous l'avons écrite pour la carte tout de même, pour en avoir le cœur
net. Si les blocs s'attendent l'un l'autre, les quatre recherches que demande une image ne
s'attendent pas, ni celles des images voisines, et la carte peut en mener beaucoup de front. Elle
trouve alors les vecteurs du processeur, tous, mais elle y met plus de temps que lui. Pour une
image, il faut 3,7 millièmes de seconde au processeur du petit portable, et une trentaine à sa
puce ; 1,7 au Xeon, et 2,2 à la Quadro, dans le cas qui lui est le plus favorable. Ce n'est pas de
comparer les blocs qui coûte : sans lire un seul pixel, la puce du portable y passerait encore 27
millièmes de seconde. C'est d'enchaîner de petites décisions, dont chacune attend la précédente.
D'autres s'y prennent autrement : ils font partir tous les blocs à la fois, sans attendre leurs
voisins, et trouvent d'autres vecteurs, donc d'autres images. C'est un choix qui se défend, mais ce
n'est plus QTGMC au bit près.

Cet essai nous a appris autre chose. La station de travail a une seconde puce, dans son processeur
(Intel HD P630), et celle-là a rendu des vecteurs faux, moins d'un sur cent, sans que rien ne le
signale. Le même programme les trouve tous justes sur les deux autres ; nous ne savons pas si la
faute est à son pilote, plus ancien, ou à un défaut de nos calculs qui ne se verrait que là. Voilà
pourquoi une puce passe un examen avant de servir. Celui de NNEDI3, elle le réussit, et elle en rend
les bons octets. Le programme de cet essai est gardé sous l'étiquette
[`essai-gpu`](https://github.com/nico579/qtgmc-rs/tree/essai-gpu/src/bin/essai).

**Lui confier davantage.** Resterait à lui donner tout ce qui suit la recherche : les moyennes, le
réaffûtage, les bornes. Nous ne l'avons pas écrit, mais imité : un programme menait le film
jusqu'aux vecteurs, pendant qu'un autre faisait faire NNEDI3 à la puce. Le petit portable irait
ainsi un quart plus vite qu'aujourd'hui, au mieux. Ce n'est pas rien ; mais il y faudrait une
douzaine d'étapes récrites pour la puce, au bit près, avec tous leurs réglages.

**Des noyaux écrits pour Intel.** Les premiers parlaient la langue de cette puce-là, avec ses
échanges entre fils et ses lectures par blocs. Ceux d'aujourd'hui sont en OpenCL ordinaire, un pixel
par fil : ils marchent partout, et vont un peu plus vite. Le compilateur d'Intel savait déjà ce que
nous lui expliquions.

**Donner de l'avance à la puce**, lui envoyer les images avant qu'on ne les demande, ou **ralentir
la puce** par l'indication que le pilote d'Intel prévoit pour cela, afin de laisser plus de watts au
processeur : ni l'un ni l'autre ne change le temps total. Il ne se perdait rien qu'on pût rattraper
ainsi.

## Refaire l'expérience

`cargo test` essaie les noyaux sur la puce de la machine, avec les réseaux des préréglages et
quelques autres, et compare chaque pixel à celui du processeur. Il ne lui faut pas même une carte :
sous Linux, [PoCL](https://portablecl.org) fait tourner OpenCL sur le processeur, et GitHub s'en
sert à chaque changement du code.

Pour comparer deux films entiers, on veut que la puce fasse toutes les images, y compris les
premières. La variable d'environnement `QTGMC_GPU_WAIT`, quelle que soit sa valeur, fait attendre
qu'elle soit prête, puis les lui donne toutes. Sous Linux et macOS :

    QTGMC_GPU_WAIT=1 qtgmc soccer_i.y4m puce.y4m opencl=True
    qtgmc soccer_i.y4m processeur.y4m
    cmp puce.y4m processeur.y4m

et sous Windows, dans l'invite de commandes :

    set QTGMC_GPU_WAIT=1
    qtgmc soccer_i.y4m puce.y4m opencl=True
    qtgmc soccer_i.y4m processeur.y4m
    fc /b puce.y4m processeur.y4m

Nous l'avons fait sur la puce Intel du petit portable, pour ce film et pour 424 autres essais tirés
de nos [vérifications](verification.md), chacun avec sa vidéo et ses réglages ; puis sur les deux
puces de la station de travail, celle de NVIDIA et celle d'Intel, pour ce film et six préréglages.
Pas un octet ne change. Les puces d'AMD et d'Apple attendent leur tour.

## La même étape, chez les autres

NNEDI3 a sa version pour cartes graphiques depuis [celle de
SEt](https://forum.doom9.org/showthread.php?t=169766), écrite en 2013 pour AviSynth.
[NNEDI3CL](https://github.com/HomeOfVapourSynthEvolution/VapourSynth-NNEDI3CL), de HolyWu, qui en
descend en partie, sert havsfunc quand on lui demande `opencl=True`.
[Asd-g](https://github.com/Asd-g/AviSynthPlus-NNEDI3CL) l'a porté pour AviSynth+, où QTGMC l'appelle
avec `EdiMode="NNEDI3CL"`. C'est le même calcul que le nôtre, organisé autrement, et la différence
instruit.

Dans NNEDI3CL, un fil de la puce s'occupe de huit pixels voisins, et si un seul est difficile, le
grand réseau les devine tous les huit. Or la puce mène ses fils par rangs, et tout le rang attend
celui qui devine. Dans notre match, un pixel absent sur six est difficile ; ainsi groupés, ils
coûtent à la puce autant que s'il y en avait près d'un sur deux. C'est cette attente que supprime la
liste du trieur.

HolyWu l'a supprimée de la même façon, et avant nous :
[nnedi3vk](https://github.com/HolyWu/VapourSynth-nnedi3vk), paru en juillet 2026, trie d'abord les
pixels, puis ne devine que les difficiles. C'est lui qu'appelle
[vs-jetpack](https://github.com/Jaded-Encoding-Thaumaturgy/vs-jetpack), la réécriture qui remplace
havsfunc, quand on lui demande la carte. Il lui faut une carte et un pilote qui parlent Vulkan 1.4 :
la puce du petit portable ne sait pas, la Quadro sait. Nous l'y avons essayé une fois, sur un film
court. Ses pixels y sont, à un centième de niveau près en moyenne, ceux du processeur ; mais QTGMC
n'y a pas gagné de temps, 61 images par seconde sous havsfunc et 79 avec vs-jetpack, contre 66 et 92
avec sneedif, dont voici l'histoire.

NNEDI3CL diffère du nôtre sur deux autres points. Les images y passent l'une après l'autre, plan par
plan, et le fil qui attend la puce ne dort pas : il tourne à vide, et prend au processeur ce qu'elle
devait lui rendre. [sneedif](https://github.com/Jaded-Encoding-Thaumaturgy/vapoursynth-SNEEDIF), qui
a repris ses calculs pour le VapourSynth d'aujourd'hui, sait mener plusieurs images à la fois. Et
les arrondis sont ceux de la carte : un pixel sur huit sort autrement, sans que l'image y gagne ni y
perde.

Sur le petit portable, cette étape demande à la puce, démarrage compris, 5 millièmes de seconde par
image avec notre version, 22 avec le NNEDI3CL d'Asd-g, 24 avec sneedif, 25 avec celui de HolyWu ; le
processeur seul en met 8. QTGMC tout entier s'en ressent. Voici le match, aux réglages ordinaires,
avec les greffons de décembre 2026, et pour chacun la meilleure façon que nous ayons trouvée de
partager le travail ; vs-jetpack, qui a les siens, reçoit nos réglages [traduits par l'un de ses
auteurs](https://github.com/emotion3459/qtgmc-convert).

| En images par seconde | Petit portable | avec sa puce | Station de travail | avec la Quadro |
|---|---|---|---|---|
| qtgmc | 53 | 66 | 127 | 147 |
| vs-jetpack, avec sneedif | 34 | 26 | 88 | 92 |
| havsfunc, avec sneedif | 27 | 19 | 65 | 60 |
| QTGMC sous AviSynth+, avec NNEDI3CL | 27 | 21 | 56 | 51 |

Ce sont des passages d'une dizaine de secondes, et chaque machine a eu sa séance : ces nombres se
comparent entre eux, mieux qu'à ceux d'en haut. La puce du petit portable ralentit les trois
autres ; elle est bien modeste, et ce n'est pas pour elle qu'ils ont écrit. Mais la Quadro n'apporte
guère davantage : 16 % à notre programme, 4 % à vs-jetpack, rien aux deux derniers. C'est toujours
la même raison : NNEDI3 n'est qu'une étape, et le processeur garde les autres. Une forte carte, à
côté d'un processeur lent, leur rendrait sans doute de vrais services ; nous n'avons pas cette
machine-là.

## Ceux qui en font davantage

D'autres ont mis QTGMC tout entier sur la carte.
[emcodem](https://forum.doom9.org/showthread.php?t=187172) l'a fait pour AviSynth : chacune de ses
fonctions rend les octets de l'original, et une autre recherche du mouvement, qui s'en écarte à
dessein, lui donne, sur une carte récente, des vitesses que le nôtre n'atteint pas. Les encodeurs de
[rigaya](https://github.com/rigaya/NVEnc) ont leur propre QTGMC, assoupli pour convenir à la carte.
Notre ambition est plus modeste : ne rien changer aux images, ne rien faire installer, et rendre
service même à un petit portable.
