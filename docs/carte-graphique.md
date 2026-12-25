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
lui parle, y aide : elle dit avec quelle exactitude chaque opération se calcule. Une puce qui
n'annonce pas la multiplication-addition en un seul arrondi, ni la division arrondie au plus proche,
n'est pas employée. Restaient deux difficultés.

La première vient du processeur. znedi3 lui demande des inverses *approchés*, que `rcpps` et
`rsqrtps` rendent en quelques cycles, et chaque fabricant a les siens. La puce doit donc se tromper
comme lui, quel qu'il soit. Nous lui avions d'abord appris la règle d'Intel ; il aurait fallu
trouver celle d'AMD. Il était plus simple de poser la question au processeur lui-même. Chez l'un
comme chez l'autre, la réponse ne dépend que des douze premiers bits de la mantisse, puis suit
l'exposant : au lancement, on l'interroge donc 12 288 fois, et l'on donne à la puce la table de ses
réponses (`estimate_tables`, dans `src/simd/inverses.rs`).

La seconde vient de la puce. znedi3 mesure le contraste de chaque fenêtre en double précision, et
beaucoup de puces, celles d'Apple et plusieurs générations d'Intel, n'ont que la simple. Mais ce
contraste est un nombre entier, divisé par un nombre entier. Pour une fenêtre de 96 pixels *v*,
c'est (96 Σv² - (Σv)²) / 96² ; et comme 96² vaut 9 fois une puissance de deux, il n'y a au fond qu'à
diviser un entier par neuf, en notant si la division tombe juste : c'est tout ce qu'il faut pour
arrondir du bon côté. Ce raccourci n'arrondit qu'une fois, là où znedi3 arrondit quatre fois ;
donne-t-il toujours le même nombre ? Nous ne l'avons pas démontré, nous l'avons vérifié. Les
fenêtres possibles sont innombrables, mais elles n'y entrent que par la somme de leurs pixels et
celle de leurs carrés, et ces couples-là se comptent : quarante-six milliards, pour les quatre
tailles de fenêtre. Ils y sont tous passés, sans une différence.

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
watts du portable. Une carte qui a sa propre alimentation devrait donc mieux faire. Mais elle ne
passera pas ces 11 millièmes, tant que le reste se fait au processeur : le match n'ira jamais 1,8
fois plus vite que sans elle.

## Ce qui n'a rien donné

**La recherche du mouvement.** Nous l'avons portée tout de même, pour en avoir le cœur net. Une
image demande 655 000 comparaisons de blocs, qui s'enchaînent ; le processeur les fait en 3,5
millièmes de seconde, et la puce de ce portable en 7,8 au mieux. D'autres s'y prennent autrement :
ils font partir tous les blocs à la fois, sans attendre leurs voisins, et trouvent d'autres
vecteurs, donc d'autres images. C'est un choix qui se défend, mais ce n'est plus QTGMC au bit près.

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
qu'elle soit prête. Sous Linux et macOS :

    QTGMC_GPU_WAIT=1 qtgmc soccer_i.y4m puce.y4m opencl=True
    qtgmc soccer_i.y4m processeur.y4m
    cmp puce.y4m processeur.y4m

et sous Windows, dans l'invite de commandes :

    set QTGMC_GPU_WAIT=1
    qtgmc soccer_i.y4m puce.y4m opencl=True
    qtgmc soccer_i.y4m processeur.y4m
    fc /b puce.y4m processeur.y4m

Nous l'avons fait sur une puce Intel, pour ce film et pour 424 autres essais tirés de nos
[vérifications](verification.md), chacun avec sa vidéo et ses réglages : pas un octet ne change.
C'est la seule puce que nous ayons essayée à ce jour ; celles de NVIDIA, d'AMD et d'Apple attendent
leur tour.

## Ceux qui en font davantage

NNEDI3 a sa version pour cartes graphiques depuis [celle de
SEt](https://forum.doom9.org/showthread.php?t=169766), écrite en 2013 pour AviSynth. havsfunc, avec
`opencl=True`, appelle
[NNEDI3CL](https://github.com/HomeOfVapourSynthEvolution/VapourSynth-NNEDI3CL), de HolyWu, qui en
descend en partie, et qui ne promet pas les octets de znedi3. D'autres ont mis QTGMC tout entier sur
la carte. [emcodem](https://forum.doom9.org/showthread.php?t=187172) l'a fait pour AviSynth :
chacune de ses fonctions rend les octets de l'original, et une autre recherche du mouvement, qui
s'en écarte à dessein, lui donne, sur une grosse carte, des vitesses que le nôtre n'atteint pas. Les
encodeurs de [rigaya](https://github.com/rigaya/NVEnc) ont leur propre QTGMC, assoupli pour convenir
à la carte. Notre ambition est plus modeste : ne rien changer aux images, ne rien faire installer,
et rendre service même à un petit portable.
