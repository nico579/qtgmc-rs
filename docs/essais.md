*[English](trials.md) | **Français***

# Ce que nous avons essayé pour faire mieux que QTGMC

Ce programme rend les images de QTGMC, à l'octet près. En l'écrivant, nous avons aussi cherché
à faire mieux, et nous n'y sommes pas parvenus. Une quinzaine d'idées ont été programmées et
mesurées, et les meilleures regardées. Plusieurs ont donné de meilleurs nombres ; aucune n'a
donné une image que l'œil ait nettement préférée. Nous les avons donc ôtées du programme : un
réglage que personne n'a de raison d'employer se paie à chaque changement, et ne rend rien.

Cette page garde leur histoire. Un échec qu'on tait, un autre le refera ; un échec qu'on
explique épargne du chemin. Et celui-ci enseigne une chose que Didée, l'auteur de la méthode,
avait comprise bien avant nous : laisser intact ce que la caméra a relevé, et montrer une image
juste, ce n'est pas la même chose.

Les mots techniques sont ceux du [guide](comprendre.md), où ils sont expliqués un à un.

## Les juges

À qui venait avec une idée nouvelle, Didée répondait, le
[15 juillet 2009](https://forum.doom9.org/archive/index.php/t-124676.html) : fais-la, et montre
la preuve. Encore faut-il s'entendre sur la preuve. Pour noter un désentrelaceur, il faut
connaître l'image qu'il aurait dû rendre, et c'est justement ce qu'une vidéo entrelacée ne dit
pas. Il faut donc fabriquer des questions dont on a la réponse. Nous l'avons fait de trois
façons.

La première est une mire immobile, faite de traits et de rayures d'un ou de deux pixels
(`tools/mire.py`). La deuxième, ce sont des scènes dessinées à cinquante images par seconde,
puis entrelacées comme le ferait une caméra : un panoramique, un zoom, des objets qui se
croisent, une caméra tenue à la main (`tools/scene.py`). La troisième vient d'une capture de
cassette VHS. De six passages, on ne garde que les trames du haut ; chacune devient une petite
image entière, et l'on réentrelace ces images deux à deux. Le grain, les contours et le
mouvement sont ceux d'une vraie bande, et cette fois la réponse est connue.

On compare alors les lignes qui manquaient à ce qu'elles devaient être. L'écart se compte en
**décibels** : un de plus, c'est une erreur plus petite d'un dixième environ ; six de plus, une
erreur moitié moindre.

Reste le dernier juge, le seul qui décide : l'œil. On lui présente deux vidéos de vingt
secondes dont les noms ont été tirés au sort, et l'on n'ouvre la clé qu'après son verdict. Ce
juge a ses limites, et il faut les dire : un seul spectateur, une seule cassette, des passages
choisis parce que les défauts s'y voient. D'autres yeux, sur d'autres images, auraient
peut-être jugé autrement.

## L'idée : ne pas toucher aux lignes relevées

QTGMC retouche tout, même les lignes que la caméra a bel et bien vues. Sur la mire, un trait
d'un pixel y perd le quart de son contraste, et des rayures d'un pixel s'y fondent en un gris
uni. On se dit aussitôt qu'il y a mieux à faire. Laissons ces lignes en paix, et n'allons
chercher dans les trames voisines que celles qui manquent, en suivant le mouvement. NNEDI3 ne
devinera plus que ce que personne n'a vu.

L'idée a un air d'évidence ; elle n'était pas neuve pour autant. Didée l'avait programmée
lui-même : c'est [MCBob](http://avisynth.nl/index.php/MCBob), publié en octobre 2006, un an et
demi avant TempGaussMC et près de quatre ans avant QTGMC. Nous reprenions donc un chemin qu'il
avait parcouru, puis quitté, en espérant que vingt ans de lectures et des machines plus rapides
nous mèneraient plus loin.

Les premiers nombres nous ont donné raison. Sur la mire, le trait retrouvait tout son
contraste, et les rayures presque tout le leur. Sur les six passages de la cassette, la méthode
battait QTGMC six fois sur six, de 1,12 décibel en moyenne :

| Passage | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|
| QTGMC | 33,37 | 31,88 | 33,10 | 30,11 | 27,20 | 32,97 |
| Lignes relevées gardées | 33,52 | 32,47 | 33,37 | 31,75 | 29,66 | 34,61 |

L'œil, lui, n'a pas vu ce progrès. Il n'a rien vu non plus quand nous avons ôté leur grain aux
lignes gardées. Ce qu'il a vu, ce sont des dents.

## D'où viennent les dents

![Le même vecteur, faux d'un pixel, donne des dents à qui garde les lignes relevées, et un léger flou à qui moyenne tout](img/dents.svg)

Un vecteur n'est jamais tout à fait juste. Supposons qu'il se trompe d'un pixel. QTGMC mêle les
lignes mal placées à celles qui le sont bien, et le bord devient un peu flou ; personne ne s'en
aperçoit. Si l'on garde les lignes relevées, au contraire, chaque ligne fausse se trouve prise
entre deux lignes exactes. Juste, faux, juste, faux : c'est un peigne, et l'œil le trouve
aussitôt. Voilà le paradoxe de cette méthode. Plus les lignes gardées sont fidèles, mieux elles
dénoncent leurs voisines.

Didée l'avait décrit le
[8 novembre 2006](https://forum.doom9.org/archive/index.php/t-117025.html), à propos de MCBob :
de gros crans paraissent là où la compensation tombe un pixel trop haut ou trop bas, et l'on ne
sait comment les reconnaître, car, pour la machine, ils ressemblent trait pour trait au cas où
elle est juste. Un an et demi plus tard, le
[8 juin 2008](https://forum.doom9.org/archive/index.php/t-133826.html), il en tirait la leçon
pour TempGaussMC. Qui s'interdit de toucher aux lignes relevées doit vérifier chaque vecteur ;
qui se le permet peut s'en dispenser, et c'est là que la méthode prend sa force. Vouloir
l'améliorer, prévenait-il, ne ferait que ramener à ce qu'on avait déjà avec MCBob et son aîné,
MVBob. Il nous a fallu le refaire pour le croire.

## Contre les dents

On peut d'abord rendre les vecteurs moins faux. Nous avons cessé de croire le mouvement
vertical que l'on mesure entre deux trames qui ne voient pas les mêmes lignes ; nous avons
moins lissé l'image où l'on cherche ; enfin nous avons repris chaque vecteur dans l'image non
lissée, par MRecalculate. À chaque fois les dents reculaient, et l'erreur avec elles. Il en
restait toujours, et l'œil les trouvait toujours.

On peut ensuite les rogner. Une garde retenait chaque ligne refaite entre ses deux voisines,
sauf là où l'image d'avant et celle d'après s'accordaient à en sortir. Les trois quarts des
dents disparaissaient, et un peu du détail avec elles ; à l'essai, c'est QTGMC qui a paru le
plus détaillé.

On peut enfin donner à chaque pixel la confiance qu'il mérite, comme font les téléphones quand
ils fondent une rafale de photos en une seule
([Wronski et ses collègues, 2019](https://arxiv.org/abs/1905.03277)). Les dents reculaient
autant, mais on y perdait cinq fois plus de décibels. La raison est instructive. Le téléphone
part d'une vraie photo, que les autres ne font qu'affiner ; quand il doute d'elles, il garde la
vraie. Nous partions, nous, d'une devinette de NNEDI3 ; quand nous doutions de la mesure, nous
retombions sur la devinette, qui vaut moins qu'une mesure un peu décalée.

Didée s'était débattu dans le même filet. À force d'écarter les défauts, constatait-il le 21
novembre 2006, sa correction écartait aussi ce qui était bon, et l'image se remettait à
scintiller là où la compensation, laissée à elle-même, était parfaite.

## Mieux mesurer le mouvement

Puisque tout dépend des vecteurs, cherchons-les autrement.

La **corrélation de phase** compare deux trames entières d'un seul coup, par leurs fréquences,
et dit de combien l'une a glissé sur l'autre, au vingtième de pixel. Or les trames d'une
cassette glissent, parfois de deux pixels. Sur nos scènes dessinées, la mesure était presque
parfaite, et là où les trames glissaient, on gagnait trois décibels. Sur la bande, les dents
ont doublé ici, octuplé là. C'est qu'une vraie scène ne se déplace pas d'un bloc : la mesure
suit fidèlement l'une des choses qui bougent, et entraîne toutes les autres avec elle. Didée
tenait cette méthode pour surfaite. Elle annonce, écrivait-il en octobre 2008, qu'une solution
existe, mais elle ne la donne pas ; pour l'obtenir, il faut revenir à la recherche par carrés.

Nous avons voulu ensuite ne comparer que des lignes relevées. D'ordinaire, on cherche dans des
images dont une ligne sur deux est devinée ; on a donc pris les seules lignes vraies d'une
trame, et on les a cherchées dans l'image complétée de l'autre. Le résultat fut moins bon que
celui de MAnalyse, la recherche de MVTools. Dans le grain d'une bande, le carré qui ressemble
le plus n'est pas toujours le bon. MAnalyse le sait, qui va de proche en proche et se méfie
d'un vecteur trop différent de ses voisins ; et cette prudence compte plus que la finesse de la
comparaison.

Puis nous avons cherché au quart de pixel, au lieu de la moitié. Les vecteurs prédisaient les
lignes manquantes de 3 à 6 % mieux. Mais plus on affine, plus on tombe dans un piège ancien :
deux trames voisines ne voient pas les mêmes lignes, un petit pas de travers mêle des lignes
devinées à des lignes vraies, la ressemblance augmente, et l'on prend pour un mouvement ce qui
n'est qu'un mélange. Les ingénieurs de la télévision connaissaient ce piège, et nous avons
essayé deux de leurs parades. L'une se montrait capricieuse sur de vraies vidéos, utile ici,
nuisible là ([Delogne et ses collègues, 1994](https://doi.org/10.1109/83.334992)) ; l'autre
gagnait 0,14 décibel et ôtait un bon quart des dents, pour un tiers de calcul en plus
([Ciuhu et de Haan, 2005](https://doi.org/10.1117/12.584602)).

Nous avons enfin changé de balance. Au lieu d'additionner les différences entre deux carrés, on
peut les transformer d'abord, comme font les codeurs vidéo : c'est la **SATD**. QTGMC sait
l'employer (`DCT=5`), et le premier regard est flatteur, car l'image garde plus de détail. Mais
cette balance donne des nombres presque deux fois plus grands, et les seuils n'ont pas bougé :
les images voisines sont plus souvent écartées, on moyenne moins, et le détail retrouvé est,
pour une part, du grain qu'on n'a plus lissé. Les seuils remis à l'échelle
(`ThSAD1=1000 ThSAD2=445 ThSCD1=540`, au lieu de 640, 256 et 300), il n'en reste rien : 31,43
décibels contre 31,44.

## Rendre l'image à QTGMC

Une question demeurait. Ce que l'œil aimait dans QTGMC, était-ce ses lignes, ou le soin qu'il
met à finir, à raviver et à apaiser ? Pour le savoir, nous lui avons donné notre image à la
place de celle de NNEDI3, ce que permet son réglage `EdiExt`. Pour la seule fois de cette
histoire, l'œil a trouvé l'image plus nette que celle de QTGMC ; mais aussi, par endroits, plus
abîmée. En ravivant tout, QTGMC ravivait les dents, et les doublait. Une dernière garde en a
ôté les quatre cinquièmes. Il n'y avait plus de défaut à voir ; il n'y avait plus, non plus, de
différence.

Voici les sept verdicts, dans l'ordre où ils sont tombés :

| En face de QTGMC | Ce qu'en a dit l'œil |
|---|---|
| les lignes relevées gardées | à peine distinctes |
| les mêmes, vecteurs repris (deux passages) | des dents, que QTGMC n'a pas |
| les mêmes, avec la garde | QTGMC plus détaillé, et sans dents |
| les mêmes, finies par QTGMC | un peu plus nettes, avec parfois plus de défauts |
| les mêmes, au quart de pixel | QTGMC un peu plus précis |
| les mêmes, avec la dernière garde | aucune différence |

La dernière version gardait 0,94 décibel d'avance que personne ne voyait, et demandait plus de
trois fois le temps de QTGMC. Nous nous sommes arrêtés là.

## Pourquoi un décibel ne se voit pas

On pourrait croire l'œil grossier. Il est seulement attentif à autre chose. Le décibel juge
chaque image à part, et fait le total de ses erreurs. L'œil regarde un film, et ce qu'il
supporte le moins, c'est une erreur qui change. Sur une scène immobile, QTGMC se trompe plus
que nous ; mais il se trompe de la même façon d'une image à l'autre, et une erreur qui ne bouge
pas passe pour un trait de la scène. La méthode fidèle, elle, est exacte sur une ligne et
approchée sur la suivante ; à chaque image les rôles s'échangent, et toute son erreur se met à
scintiller.

D'autres l'avaient constaté avant nous. En février 2012, le laboratoire vidéo de l'université
de Moscou
[comparait les désentrelaceurs](https://compression.ru/video/deinterlacer/deint_comparison.pdf) :
MCBob y devançait QTGMC en décibels, et c'est pourtant QTGMC qu'on emploie. (Pas toujours, il
est vrai : en [août 2010](https://forum.doom9.org/archive/index.php/t-124676.html), un habitué
de doom9 tirait encore de MCBob, sur certaines vidéos, ses meilleurs résultats.) Didée
lui-même, ajoutant à TempGaussMC un mode qui rend les lignes relevées, y gagnait 4,8 décibels
et s'en amusait, le 1er mars 2010 : cela ferait belle figure dans un tableau, quand l'œil nu
n'y voyait guère de différence.

## Et les réseaux de neurones ?

QTGMC date de 2010, et la question vient d'elle-même : les réseaux de neurones ne l'ont-ils pas
dépassé ? Remarquons d'abord qu'il en contient un. NNEDI3, qui devine les lignes manquantes,
est un petit réseau de neurones, instruit sur des images. La différence n'est donc pas qu'on
devine ou qu'on ne devine pas ; elle est dans ce qu'on fait ensuite de la devinette. QTGMC la
mêle à ce que les trames voisines ont vu, et borne le tout par elles.

Qu'a-t-on mesuré ? Le même laboratoire de Moscou tient un
[classement](https://videoprocessing.ai/benchmarks/deinterlacer.html) public. Sur trente
séquences modernes et nettes, entrelacées pour l'occasion, les meilleurs réseaux y devancent
les méthodes ordinaires d'environ quatre décibels, ce qui est beaucoup. Mais QTGMC n'y figure
pas, et la [règle du jeu](https://videoprocessing.ai/benchmarks/deinterlacer-methodology.html)
l'en écarterait dans son état ordinaire, car elle exige que les lignes relevées ressortent
intactes. Aucun des six articles que nous avons lus ne le cite non plus. Deux d'entre eux
([2020](https://arxiv.org/abs/2011.13675), [2021](https://arxiv.org/abs/2109.14151))
s'adressent aux vieilles vidéos, et en ont fait noter des images par quinze, puis par vingt
observateurs ; mais ils ne s'y mesurent qu'à d'autres réseaux. La mesure qu'il faudrait, un
réseau récent et QTGMC devant la même vieille cassette, personne ne l'a publiée, à notre
connaissance.

Que dit-on, faute de mesure ? Ceux qui ont essayé ne s'accordent pas. Sur une VHS, l'un
trouvait en janvier 2022 que QTGMC l'emportait encore de loin sur les modèles Dione de Topaz ;
un autre, en juillet et
[dans le même fil](https://forum.doom9.org/archive/index.php/t-183124.html), que ces modèles,
une fois modifiés leurs réglages cachés, gardaient bien plus de détail, quitte à reprendre à la
main une dizaine de sauts dans un film. L'auteur de Hybrid, après de premiers essais de trois
réseaux publiés, n'y voyait [en juin 2024](https://forum.selur.net/printthread.php?tid=3749)
aucun vrai gain sur QTGMC, sinon de petits détails sur certaines images ; un habitué de doom9
trouvait l'un d'eux,
[en décembre 2024](https://forum.doom9.org/archive/index.php/t-185956.html), stable, mais lissé
comme après un débruitage.

Nous n'écrirons donc pas que QTGMC est le meilleur de tous : personne ne l'a montré, ni le
contraire. Mais pour rester fidèle à une vieille cassette, c'est lui que nous choisissons
aujourd'hui, et voici pourquoi. Rien de ce que nous avons essayé ne l'a battu à l'œil. Il reste
entre les bornes que lui fixent l'image présente et ses voisines ; un grand réseau, lui,
complète d'après ce qu'il a vu ailleurs, et quand il se trompe, rien n'avertit, car il se
trompe avec vraisemblance. Enfin chacun de ses pas se lit et s'explique, et le résultat se
refait à l'octet près, sans carte graphique, aujourd'hui comme dans vingt ans.

Si vous pensez autrement, `tools/scene.py refield` fabrique la preuve à partir de n'importe
quelle vidéo entrelacée : il n'en garde que les trames du haut, les réentrelace deux à deux, et
conserve la réponse. Nous lirions le résultat avec plaisir, quel qu'il soit.

## Ce qui a servi

Tout cela n'a pas été perdu, mais ce qui a servi n'est pas ce que nous cherchions. En regardant
pourquoi QTGMC hésitait, nous avons vu que le grain de la bande lui faisait prendre des images
voisines pour une autre scène, une fois sur cinq entre trames qui voient les mêmes lignes. Deux
réglages y remédient, `ThSCD1=300 ChromaMotion=False`, et l'image cesse de passer sans raison
du net au mou. Nous avons vu aussi qu'une protection du script d'origine ne jouait plus dans la
version que nous reproduisons : l'option `--scene-cuts` la rétablit. Le
[carnet](pipeline-qtgmc.md#la-détection-de-changement-de-scène) donne les mesures de l'un et de
l'autre.

Le reste de l'effort est allé à la vitesse, et c'est là qu'il a le mieux payé. Didée l'écrivait
le 30 décembre 2009 : on ne se plaint guère que TempGaussMC ne soit pas assez bon, on se plaint
souvent qu'il soit trop lent.

## Ce qui reste à essayer

Didée a laissé deux pistes, et nous ne les avons pas suivies jusqu'au bout.

La première tiendrait en quelques lignes. L'image où l'on cherche le mouvement est floutée
exprès, pour que les seuils fonctionnent ; or ce flou ôte des détails, et la recherche pourrait
en souffrir. Mieux vaudrait, pensait-il, chercher dans l'image calmée mais nette, puis mesurer
les vecteurs trouvés dans l'image floutée. Un essai rapide l'avait déçu, sans qu'il sût, le 1er
mars 2010, si la faute était à l'idée, à son script ou à l'outil. Nos mesures accusent plutôt
l'idée : sur la bande, les vecteurs cherchés dans l'image floutée prédisaient presque toujours
mieux la vérité que ceux de l'image nette. Le flou ôte du détail, mais il ôte aussi du grain,
et il efface ce qui distingue deux trames qui n'ont pas vu les mêmes lignes.

La seconde regarde l'outil lui-même, MVTools. Didée aurait voulu, le 15 juillet 2009, que l'on
pèse la ressemblance de deux carrés d'après ce qu'ils contiennent ; que deux vecteurs voisins
se tiennent d'autant mieux que leurs carrés se ressemblent ; que l'on cherche ensemble le
mouvement vers l'avant et le mouvement vers l'arrière, pour retenir ceux qui s'accordent. À
quoi bon, demandait-il, réclamer une essence toujours plus raffinée ? C'est un moteur plus
puissant qu'il faut.

Quant à la voie que nous avions prise, il l'avait jugée dès le
[23 août 2010](https://forum.doom9.org/archive/index.php/t-124676.html). On lui parlait encore
de MCBob. Il répondit qu'il ne se souciait plus de ce dinosaure : quelques jolies trouvailles,
mais une conception viciée dans son ensemble. Nous lui laissons le dernier mot.
