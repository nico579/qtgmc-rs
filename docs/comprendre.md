*[English](understanding.md) | **Français***

# Comprendre qtgmc

Ce document s'adresse à quelqu'un qui n'a jamais ouvert un livre de traitement d'images. Il
part de ce qu'on voit sur l'écran et descend pas à pas jusqu'aux octets. Chaque mot
technique est expliqué à sa première rencontre, et repris dans le lexique à la fin. On peut
s'arrêter au bout de n'importe quelle partie : ce qu'on a lu forme déjà un tout, et la suite
ne fait que le préciser. Pour seulement se servir du programme, le [README](../README.fr.md)
suffit.

1. [Le problème et l'idée](#1-le-problème-et-lidée)
2. [La chaîne, étape par étape](#2-la-chaîne-étape-par-étape)
3. [Les notions dont on se sert](#3-les-notions-dont-on-se-sert)
4. [Chaque étape de près](#4-chaque-étape-de-près)
5. [Les réglages](#5-les-réglages)
6. [Comment le programme est fait](#6-comment-le-programme-est-fait)
7. [Où trouver chaque notion](#7-où-trouver-chaque-notion)
8. [Ceux à qui l'on doit tout cela](#8-ceux-à-qui-lon-doit-tout-cela)
9. [Lexique](#9-lexique)

## 1. Le problème et l'idée

### Une image prise en deux fois

Prenons une vieille cassette et regardons-la image par image. Quelqu'un traverse la pièce.
Arrêtons la lecture : le mur du fond est net, mais la personne est hérissée de franges
horizontales, comme si on avait passé un peigne sur l'image.

![Le peigne : une ligne sur deux montre l'objet à un autre instant](img/peigne.svg)

D'où viennent ces franges ? La caméra n'a pas pris l'image d'un seul coup. Elle a relevé
d'abord une ligne sur deux, la première, la troisième, la cinquième ; puis, un cinquantième
de seconde plus tard, les autres. Entre-temps la personne a fait un bout de chemin. L'image
arrêtée réunit donc deux instants : une ligne sur deux montre la personne ici, et la
suivante un peu plus loin. Le mur, lui, n'a pas bougé ; ses deux moitiés s'accordent, et
l'on ne voit rien.

Chacune de ces moitiés s'appelle une **trame**, et le procédé, l'**entrelacement**. Ce
n'était pas une négligence, c'était une trouvaille. Vers 1930, on ne savait transmettre
qu'un petit nombre de lignes par seconde. En envoyait-on vingt-cinq images entières, l'écran
clignotait ; en envoyait-on cinquante, il fallait se contenter de moitié moins de lignes.
Fritz Schröter, chez Telefunken, puis Randall Ballard, chez RCA, proposèrent d'envoyer les
lignes une sur deux : cinquante coups de pinceau par seconde, et tout de même, sur ce qui ne
bouge pas, toutes les lignes. Le téléviseur à tube dessinait chaque trame à son heure, et
l'œil faisait le reste. Personne ne voyait de peigne, pour la bonne raison que personne ne
voyait jamais deux trames ensemble.

Nos écrans, eux, allument toutes leurs lignes à la fois. Il faut donc leur donner des images
entières, et refaire pour chaque trame les lignes qui lui manquent. C'est ce qu'on appelle
**désentrelacer**.

### Deux mauvaises réponses

Deux solutions viennent aussitôt à l'esprit. Elles sont mauvaises toutes les deux, mais
leurs défauts sont si exactement contraires qu'ils indiquent la bonne.

La première est de réunir les deux trames telles qu'elles sont. Sur le mur, le résultat est
parfait, puisque rien n'y a bougé ; sur la personne, c'est le peigne.

La seconde est d'oublier l'autre trame, et d'inventer les lignes manquantes d'après leurs
voisines du dessus et du dessous. Le peigne disparaît. Mais considérons un détail très fin,
le bord d'une table, qui n'occupe qu'une seule ligne. Cette ligne appartient à une trame et
pas à l'autre. L'image fabriquée d'après la première montre donc le bord de la table ; celle
qu'on tire de la seconde n'en a jamais entendu parler, et montre le mur à la place. Le bord
de la table apparaît et disparaît, vingt-cinq fois par seconde.

![Un trait d'une seule ligne clignote quand chaque trame est complétée sans regarder l'autre](img/scintillement.svg)

Ainsi la première méthode échoue sur ce qui bouge, et la seconde sur ce qui ne bouge pas.
On pourrait se dire : prenons l'une ici, l'autre là. Beaucoup de désentrelaceurs font ainsi,
et le résultat dépend alors tout entier d'une décision, « ceci bouge-t-il ? », que le
moindre grain de l'image suffit à fausser. QTGMC pose une autre question.

### L'idée de QTGMC

Que savons-nous d'une ligne absente à cet instant ? Que la caméra l'a relevée un cinquantième
de seconde plus tôt, et qu'elle la relèvera un cinquantième de seconde plus tard. Si l'objet
n'a pas bougé, il n'y a qu'à la reprendre. S'il a bougé, il n'y a encore qu'à la reprendre,
mais là où il était. La question n'est donc pas de savoir si un objet a bougé ; elle est de
savoir **où il était**.

![La ligne qui manque ici a été vue un instant plus tôt, à une autre place](img/idee.svg)

Répondre à cette question, c'est **estimer le mouvement** : pour chaque petit carré de
l'image, chercher dans l'image voisine le carré qui lui ressemble le plus. Aller prendre ce
carré à son ancienne place pour le poser à la nouvelle, c'est **compenser le mouvement**.
Une fois le mouvement compensé, tout se passe comme si rien n'avait bougé, et le cas
difficile est ramené au cas facile.

Reste à employer ce secours. On pourrait copier les lignes manquantes ; la moindre erreur sur
le mouvement se verrait. QTGMC fait plus prudent. Il part de la seconde des mauvaises
réponses, celle qui clignote, et fait la moyenne de chaque image avec ses voisines, après
avoir remis chaque chose à sa place. Le bord de la table, présent une fois sur deux, y
devient un trait stable, de force moyenne. Il ne clignote plus. Il est un peu pâle : il reste
à lui rendre sa netteté, sans dépasser ce que la caméra a vu.

![Moyenner dans le temps change un clignotement en un trait stable, qu'il reste à renforcer](img/moyenne.svg)

Toute la méthode tient dans ces trois verbes : **compléter** chaque trame, **moyenner** le
long du mouvement, **raviver** ce que la moyenne a pâli. Le reste n'est que précautions ;
mais les précautions sont nombreuses, et l'on va voir que chacune répond à un défaut que
quelqu'un, un jour, a vu sur un écran.

### Ce que disent les lettres

L'idée est celle de Didée, un habitué du forum doom9. Il l'y publia le 16 mai 2008, pour
quelqu'un dont les rayures, une fois désentrelacées, scintillaient obstinément. Il nomma son
script TempGaussMC, et l'on dit d'ordinaire TGMC : *temporal*, *Gauss*, *motion compensated*.
Quatre lettres, quatre idées, dont chacune répond à une difficulté que la précédente laissait
entière. Nous venons d'en rencontrer trois sans les nommer ; mettons-les à leur place.

![Le temps, le mouvement, la compensation, et la cloche de Gauss](img/quatre-lettres.svg)

**T, le temps.** À qui demander la ligne qui manque ? Les pixels d'à côté montrent autre chose.
Les images d'avant et d'après montrent la même chose, à un autre moment ; c'est donc à elles
qu'on s'adresse, et c'est entre elles que se fera la moyenne.

**M, le mouvement.** Mais la même chose n'y est pas forcément à la même place, puisqu'elle a pu
bouger dans l'intervalle. Il faut savoir où elle était, et on le cherche, petit carré par petit
carré.

**C, la compensation.** Savoir où une chose était ne sert à rien si l'on ne va pas l'y prendre. On
ramène donc chaque carré à la place qu'il occupe maintenant. Didée disait que sa méthode suppose
que tout bouge ou, si l'on préfère, que rien ne bouge, puisque le mouvement est défait. Aussi ne
se demande-t-elle jamais ce qui est immobile ; et comme elle ne le devine pas, elle ne risque pas
de le deviner mal.

**G, Gauss.** Voilà cinq images remises d'accord. Il reste à les mélanger, et l'on bute sur une
dernière question : quelle part faire à chacune ? L'image présente a six voix, ses deux
voisines en ont quatre, les deux suivantes une seule. Rangées côte à côte, ces parts dessinent
une **cloche**, celle à laquelle Carl Friedrich Gauss a laissé son nom. C'est la moins évidente
des quatre lettres. On y verrait volontiers une coquetterie de géomètre, et l'on se dirait que
des parts égales feraient aussi bien ; or des parts égales laisseraient clignoter le bord de la
table. Nous verrons [d'où vient cette cloche](#la-cloche-de-gauss), puis [comment elle fait
taire le clignotement](#une-moyenne-qui-fait-taire-le-clignotement).

Le nom ne suit pas l'ordre du travail, où l'on pèse en dernier. Il ne dit pas tout non plus : de
nos trois verbes, compléter, moyenner, raviver, il ne retient que le deuxième. C'est que le cœur
de la méthode est là.

Quant au Q, c'est celui de *quick*, rapide. En 2010, un autre habitué, -Vit-, reprit le script
pour le rendre plus prompt et plus facile à régler, et c'est sous ce nom de QTGMC qu'on le
connaît. Ces scripts assemblent des outils écrits par une douzaine d'autres personnes, qu'on
nommera à la fin. Le programme de ce dépôt refait leur travail d'un seul tenant, et rend les
mêmes images, à l'octet près.

## 2. La chaîne, étape par étape

Regardons maintenant la machine entière, d'assez loin pour n'en voir que les rouages. Les
nombres donnés ici sont ceux du réglage ordinaire, nommé *Slower*.

![Les deux voies de la chaîne : l'une cherche le mouvement, l'autre fabrique l'image](img/chaine.svg)

Elle a deux voies. Celle du haut ne sert qu'à trouver le mouvement, et ses images ne
sortiront jamais du programme ; on peut donc les flouter et les malmener, pourvu que la
recherche y gagne. Celle du bas fabrique l'image qu'on verra, et là chaque retouche se paie.
Cette séparation est peut-être l'idée la plus féconde de la méthode, et Didée y voyait la clef de
tout le reste : **on n'est pas tenu de chercher dans l'image qu'on montrera**.

**D'abord, doubler les lignes.** Chaque trame est complétée par un calcul rapide, d'après
les lignes du dessus et du dessous. De vingt-cinq images entrelacées on en tire cinquante,
entières, qui clignotent. Cette opération s'appelle le **bob**, du nom du petit sautillement
qu'elle donne à l'image.

**Préparer une image pour chercher.** Chercher le mouvement dans des images qui clignotent, ce
serait demander son chemin à quelqu'un qui change d'avis tous les cinquantièmes de seconde. Le
pis est qu'on obtiendrait une réponse. Un détail qui saute d'une ligne à l'autre a l'air de
bouger ; la recherche suivrait donc le clignotement, et les images voisines, ramenées d'après
elle, ressembleraient à la nôtre jusque dans ses défauts. Leur moyenne n'y changerait plus
rien. On commence donc par faire la moyenne de cinq images successives, pesées selon la cloche,
sans s'occuper du mouvement, qu'on ne connaît pas encore : c'est le T et le G, sans le M ni le
C. Le clignotement s'éteint, mais tout ce qui bouge laisse une traînée. Une **réparation**
regarde alors où la moyenne a changé l'image : si c'est sur quelques lignes à peine, c'était du
clignotement, et l'on garde ; si c'est sur une région plus haute, c'était du mouvement, et l'on
rend l'image d'origine. Un léger flou adoucit enfin les contours, pour une raison [qu'on
verra](#une-image-faite-pour-chercher).

**Chercher le mouvement.** L'image est découpée en carrés de seize pixels de côté, qui se
recouvrent de moitié ; pour une cassette, cela en fait près de six mille. À chacun, on
demande où il se trouvait dans l'image d'avant, dans celle d'après, et dans les deux images à
deux pas de là. La réponse, tant de pixels vers la droite, tant vers le bas, s'appelle un
**vecteur**. Ce travail est l'un des plus longs de la chaîne, et tout le reste s'y appuie.

**Refaire l'image, avec soin.** On revient à la trame d'origine, et on la complète une
seconde fois, sans hâte. Un petit réseau de neurones, NNEDI3, devine chaque pixel manquant
d'après les quatre-vingt-seize pixels qui l'entourent. L'image y gagne des contours nets, et
sans escaliers. Mais elle clignote encore, puisqu'elle ignore les autres trames.

**Moyenner le long du mouvement.** Chaque carré est alors mélangé à ceux que les vecteurs
désignent dans les quatre images voisines. L'image courante compte pour six parts, ses deux
voisines pour quatre chacune, les deux suivantes pour une : les quatre lettres sont ici à
l'ouvrage ensemble. Un carré mal retrouvé, qui ne ressemble pas à ce qu'il devrait être, compte
moins, ou pas du tout. Le clignotement s'éteint, et le bruit avec lui : il n'est jamais deux fois
le même d'une image à l'autre, si bien que la moyenne le réduit de moitié.

**Raviver.** La moyenne a pâli les détails fins. On compare donc l'image à une version
d'elle-même volontairement floue : ce qui a disparu dans la version floue, c'est justement le
détail. On ajoute à l'image une fois et demie cette différence.

**Tenir la bride.** Un réaffûtage laissé à lui-même fabrique des liserés autour des objets.
Chaque pixel est donc retenu entre deux bornes : la plus petite et la plus grande valeur que
prend ce même point dans l'image de NNEDI3 et dans ses deux voisines, ramenées à leur place
par les vecteurs. On rend ainsi la netteté, jamais plus que la caméra n'en a vu.

**Apaiser une dernière fois.** Une seconde moyenne le long du mouvement, plus courte et plus
méfiante, emporte le grain qui reste et ce que le réaffûtage a pu réveiller ; une seconde
réparation s'assure qu'elle n'a rien traîné derrière elle. L'image est finie.

On voit qu'à chaque pas en avant répond un garde-fou. La moyenne est utile, mais elle traîne :
on répare. Le réaffûtage est utile, mais il déborde : on borne. Le mouvement est utile, mais
il se trompe : on pèse chaque carré selon sa ressemblance. Une méthode qui n'aurait que les
pas en avant serait plus simple, et insupportable à regarder.

## 3. Les notions dont on se sert

Il en faut peu, et aucune n'est difficile. Celui qui les connaît déjà peut passer à la
[partie suivante](#4-chaque-étape-de-près).

### Une image est un tableau de nombres

Approchons-nous d'un écran jusqu'à ne plus voir que des petits carrés unis : ce sont les
**pixels**. À chacun correspond un nombre qui dit sa clarté, de 0 pour le noir à 255 pour le
blanc. L'image entière n'est rien d'autre que ce tableau. Tout ce que fait le programme, il
le fait avec des additions, des multiplications et des comparaisons entre ces nombres ; il
n'a jamais « vu » ni mur ni visage.

![Un morceau d'image, et les nombres qui le composent](img/pixels-nombres.svg)

Pourquoi s'arrêter à 255 ? Parce qu'un nombre de 0 à 255 tient dans un **octet**, la plus
petite case qu'une machine manie d'ordinaire. Une image de cassette compte environ quatre
cent mille pixels ; il y en a cinquante par seconde. On comprend qu'on tienne aux petites
cases.

Il arrive pourtant qu'elles soient trop petites. Un ciel du soir s'assombrit si lentement qu'il n'a
parfois que quelques-uns de ces nombres à lui, et l'on y voit des marches. Un octet est fait de huit
**bits**, huit chiffres qui valent 0 ou 1. Avec dix bits au lieu de huit, comme le font les bons
appareils, on compte 1 024 clartés du noir au blanc ; avec seize, 65 536. Les marches deviennent
invisibles, et chaque pixel prend deux octets. Le programme traite ces vidéos comme les autres, en
plus de temps, et nous garderons ici l'échelle de 0 à 255.

### La clarté et la couleur, rangées à part

La couleur demande deux nombres de plus. On pourrait croire qu'on range alors le rouge, le
vert et le bleu ; la télévision fait autrement. Elle met d'un côté la clarté, qu'on nomme
**luma**, et de l'autre deux nombres qui disent de combien la couleur s'écarte du gris, la
**chroma**. L'idée est de l'ingénieur français Georges Valensi, en 1938 : un poste noir et
blanc n'aurait qu'à ignorer les deux derniers.

Elle a eu une suite qu'il n'avait peut-être pas prévue. Notre œil distingue finement les
clartés et grossièrement les couleurs. On peut donc ne garder qu'une couleur pour deux
pixels, ou pour quatre, sans que personne s'en aperçoive.

![Une couleur pour un, deux ou quatre pixels](img/couleur.svg)

Ces rangements portent des noms de code, 4:4:4, 4:2:2, 4:2:0. Une cassette numérisée est
d'ordinaire en 4:2:2. Le programme traite la luma et chacune des chromas comme trois images,
l'une après l'autre ; dans ce qui suit, on ne parlera presque que de la première.

### La moyenne, et ce qu'elle fait au bruit

Remplaçons chaque pixel par la moyenne de lui-même et de ses voisins : l'image devient
floue. Le plus souvent on **pèse** les voisins, on donne plus de voix au pixel du milieu et
moins à ceux qui s'en éloignent. Le nombre de voix de chacun s'appelle son **poids**.

![Un flou est une moyenne pesée](img/flou.svg)

Une moyenne a deux effets, et toute la difficulté du métier vient de ce qu'ils sont
inséparables. Elle étale les détails : c'est le défaut. Elle efface le **bruit**, ce grain
qui fourmille dans les images anciennes : c'est la qualité. Le bruit est en effet une erreur
que chaque pixel commet pour son compte, tantôt en plus, tantôt en moins ; en additionnant,
les erreurs se contrarient, tandis que l'image, qui dit partout la même chose, s'accumule.
Avec les poids 1, 4, 6, 4, 1, ceux de QTGMC, il en reste à peu près la moitié.

Il y a pourtant un moyen de garder la qualité sans le défaut : c'est de faire la moyenne non
plus entre pixels voisins, mais entre images successives. Un pixel du mur montre le même
point du mur dans toutes les images ; la moyenne ne l'étale pas, elle ne fait que le
nettoyer. À une condition : que rien n'ait bougé, ou qu'on ait remis chaque chose à sa place.
On voit revenir par un autre chemin le T de TGMC, et l'on comprend que le M et le C
l'accompagnent.

### La cloche de Gauss

D'où sortent ces poids, 1, 4, 6, 4, 1 ? De la plus simple des moyennes, répétée. Mélangeons
chaque image à la suivante, à parts égales : 1 et 1. Recommençons sur les images obtenues ; celle
du milieu a servi deux fois, et les parts sont 1, 2, 1. Encore une fois, et l'on a 1, 3, 3, 1 ;
encore une, et voici 1, 4, 6, 4, 1. Chaque nombre est la somme des deux qui le surmontent : c'est
le triangle de Pascal.

![Des moyennes de deux, répétées, dessinent peu à peu une cloche](img/cloche.svg)

Plus on répète, mieux les barres se rangent sous une même courbe, en forme de cloche. Abraham de
Moivre s'en aperçut en 1733, en étudiant le jeu de pile ou face. Gauss la rencontra en 1809 par
un tout autre chemin. Il calculait la marche des astres d'après des observations dont aucune
n'était tout à fait juste, et se demandait comment les erreurs doivent se répartir pour que la
moyenne des mesures soit le meilleur parti qu'on en puisse tirer. Il trouva la même cloche :
beaucoup de petites erreurs, peu de grandes, autant d'un côté que de l'autre. Elle a gardé son
nom.

Ce n'est pas une rencontre fortuite. Une erreur de mesure est d'ordinaire la somme d'une foule
de petites causes, dont chacune pousse d'un côté ou de l'autre, comme à pile ou face ; et
Laplace montra en 1810 que de telles sommes finissent par dessiner la cloche. Chacune de ces
causes est un caprice ; leur foule est une loi. Le grain d'une vieille image est à peu près de
cette sorte. Il ne faudrait pourtant pas y croire trop fort, et Henri Poincaré s'en amusait : «
Tout le monde y croit cependant, me disait un jour M. Lippmann, car les expérimentateurs
s'imaginent que c'est un théorème de mathématiques, et les mathématiciens que c'est un fait
expérimental. »

Que gagne-t-on à peser ainsi les images ? Deux choses. La première est de bon sens : une image
proche ressemble à la nôtre plus qu'une image lointaine, et si la recherche du mouvement s'est
trompée quelque part, il vaut mieux que l'erreur ait peu de voix. La seconde est propre à notre
affaire, et c'est elle qui a décidé Didée ; on la trouvera
[à la partie suivante](#une-moyenne-qui-fait-taire-le-clignotement).

### Le plus petit et le plus grand

Au lieu de la moyenne de trois voisins, prenons le plus petit des trois, puis, dans l'image
obtenue, le plus grand des trois. On s'attendrait à revenir au point de départ. Regardons :

![Le minimum puis le maximum effacent ce qui est étroit](img/minimum-maximum.svg)

Le plateau est revenu, mais le pic, non. Il était si étroit que le premier passage l'avait
entièrement effacé ; le second n'a plus trouvé de quoi le refaire. Voilà donc une opération
qui trie les choses d'après leur largeur, sans s'occuper de leur force, ce dont aucune
moyenne n'est capable. Georges Matheron et Jean Serra en ont fait toute une théorie à l'École
des mines à partir de 1964, pour étudier des minerais ; on l'appelle la **morphologie
mathématique**. QTGMC s'en sert pour distinguer un clignotement, haut d'une ligne ou deux,
d'une traînée, qui en couvre bien davantage.

### Deviner entre deux nombres

Il manque une ligne entre deux autres. Le plus simple est de prendre leur milieu. Mais si
les lignes montent de plus en plus vite, le milieu est trop haut ; si elles ralentissent, il
est trop bas. On fait mieux en regardant une ligne de plus de chaque côté, et en faisant
passer une courbe lisse par les quatre points.

![Une courbe lisse par quatre points donne la valeur du milieu](img/interpolation.svg)

C'est ce qu'on appelle **interpoler**. La courbe employée ici est celle d'Edwin Catmull et
Raphael Rom, de 1974, conçue pour le dessin par ordinateur. On remarquera les poids négatifs
des lignes éloignées : ce sont eux qui donnent à la courbe son élan. Une moyenne ordinaire
n'en a pas, et amollit les contours.

## 4. Chaque étape de près

Reprenons la chaîne dans l'ordre, cette fois avec les nombres.

### Doubler les lignes

La trame a relevé une ligne sur deux. Celles-là, on les recopie. Pour chacune des autres, on
fait passer une courbe par ses quatre voisines connues, comme on vient de le voir. Quelques
additions par pixel suffisent.

Voyons ce que devient alors le bord de la table, ce trait d'une seule ligne dont on parlait
au début. Dans la trame qui l'a relevé, il est là, avec toute sa force ; disons 100. Dans
l'autre, les quatre voisines ne montrent que du mur, et la courbe donne du mur : 0. D'image
en image, on lit 100, 0, 100, 0, et ainsi de suite.

### Une moyenne qui fait taire le clignotement

Comment éteindre une alternance ? On songe d'abord à la moyenne la plus simple, trois images à
parts égales. Essayons-la sur le bord de la table. Autour d'une image où il se trouve, ses deux
voisines ne l'ont pas : il en reste un tiers. Autour d'une image où il manque, les deux voisines
l'ont : en voilà deux tiers. Le bord clignote toujours, mais à contretemps. Nous voulions éteindre
le clignotement ; nous n'avons fait que le retourner.

![À parts égales, le clignotement s'inverse ; avec les poids 1, 2, 1, il s'éteint](img/contretemps.svg)

Le remède se lit sur la figure. Il faut que l'image du milieu pèse autant que ses deux voisines
réunies : 1, 2, 1. Celles qui ont vu le bord disposent alors de la moitié des voix, celles qui ne
l'ont pas vu de l'autre moitié, quelle que soit l'image d'où l'on part. On trouve 50, toujours
50. C'est par cet exemple que Didée expliquait son G. Il ne l'a pas choisi pour la beauté de la
courbe, mais parce qu'entre trois images, si l'on traite l'avant comme l'après, aucune autre
façon de peser n'éteint l'alternance.

QTGMC regarde un pas plus loin : cinq images, et les poids 1, 4, 6, 4 et 1. La première, la
troisième et la cinquième viennent de la même sorte de trame ; ensemble, elles ont
1 + 6 + 1 = 8 voix. La deuxième et la quatrième viennent de l'autre sorte ; elles en ont
4 + 4 = 8 aussi. L'alternance n'est pas diminuée, elle est supprimée.

On aurait tort d'y voir un hasard. Ces poids sont nés d'une moyenne de deux, répétée ; or
mélanger une image à la suivante, c'est déjà mélanger les deux sortes de trames à parts égales,
et l'alternance y disparaît du premier coup. Toutes les rangées du triangle ont donc la même
vertu. Pourquoi, alors, ne pas s'en tenir à deux images ? Parce que leur moyenne tomberait entre
deux instants, et ne conviendrait à aucun. Que les mêmes nombres dessinent la cloche et fassent
taire le clignotement, -Vit- y voyait une fatalité mathématique bien commode.

Mais nous n'avons encore que le T et le G. Cette moyenne ne s'est pas inquiétée du mouvement, et
une personne qui marche y laisse cinq silhouettes pâles, l'une derrière l'autre.

### Réparer

Il faudrait donc garder l'effet de la moyenne sur le bord de la table, et l'annuler sur la
personne. À quoi reconnaître l'un de l'autre ? Faisons la différence entre l'image d'avant
et l'image d'après la moyenne. Sur le bord de la table, elle est forte, mais elle n'a qu'une
ligne de haut. Sur la personne, elle est forte aussi, et haute de dix lignes, de vingt, de
cent. C'est la hauteur qui les distingue, et nous avons justement une opération qui trie les
choses d'après leur taille.

![La différence étroite s'efface, la haute revient](img/reparation.svg)

Le plus petit de cinq lignes voisines, puis le plus grand de cinq : la différence étroite a
disparu, la haute est toujours là. Partout où il en reste, on rend l'image d'avant. La règle
tient en peu de mots : **un changement haut de quatre lignes au plus est un clignotement
guéri ; un changement plus haut est un dégât**. Elle se trompe quelquefois. Du moins ses
erreurs ne se voient-elles pas ici, sur une image qui ne sera pas montrée.

### Mesurer la ressemblance

Chercher le mouvement, c'est comparer des morceaux d'image. Comment décider que deux carrés se
ressemblent ? On les pose l'un sur l'autre, on fait la différence pixel par pixel, on oublie les
signes, et on additionne.

![Deux carrés, et la somme de leurs écarts](img/ressemblance.svg)

Ce total se nomme la **SAD**, de l'anglais *sum of absolute differences*. On aurait pu élever
les écarts au carré, comme le font volontiers les physiciens ; mais une simple somme va plus
vite, et les processeurs ont même une instruction faite pour elle.

Ce nombre servira deux fois. Il sert d'abord à choisir, entre plusieurs carrés, celui qui
ressemble le plus. Il sert ensuite à savoir si ce meilleur est bon, car le meilleur peut être
fort mauvais : si l'objet qu'on cherche était caché, il n'y a rien de bon à trouver.

### Une image faite pour chercher

Ce second emploi cache un piège, et Didée l'a vu. Un détail bien marqué, un trait, un contour,
donne une grande SAD pour peu de chose : que le trait ait glissé d'un quart de pixel, ou que le
bob l'ait mal deviné, et les écarts s'ajoutent sur toute sa longueur. On refuserait donc le
secours des images voisines tout le long des contours, c'est-à-dire là où le clignotement se voit
le plus. Être partout moins sévère ne vaudrait pas mieux, car on laisserait passer les vraies
erreurs.

Ne pouvant rendre le juge plus fin, Didée lui présente l'affaire autrement : il garde la
sévérité, et c'est l'image qu'il adoucit. On floute donc celle où l'on cherche, selon une
cloche de Gauss encore, étalée cette fois entre pixels voisins. Les détails y perdent leurs
pointes, et leurs écarts redeviennent raisonnables. -Vit- avait d'abord écrit que ce flou
servait à effacer le grain ; Didée le reprit là-dessus, la moyenne de cinq images s'en étant
déjà chargée. Trop de flou, il est vrai, effacerait les détails qui permettent de se repérer ;
on rend donc à l'image floue un peu de l'autre, par petites doses.

On étire enfin les clartés. Une vidéo n'emploie d'ordinaire que les valeurs de 16 à 235 ; étalées
de 0 à 255, elles font mieux voir les écarts. Ce dernier geste n'est ni de Didée ni de -Vit- :
HolyWu l'a ajouté quand il a fallu transcrire le script. Il a son revers, car il regrossit les
écarts que le flou venait de réduire ([le détail est ailleurs](ecarts.md)).

### Chercher de proche en proche

Il reste à savoir où regarder. Essayer tous les déplacements jusqu'à seize pixels, dans
toutes les directions, ferait 1 089 essais par carré ; avec près de six mille carrés et
quatre images voisines, vingt-cinq millions de comparaisons, pour une seule image. On
procède comme un promeneur qui cherche, dans le brouillard, le fond d'une vallée. Il tâte le
terrain autour de lui, fait quelques pas du côté où cela descend, et recommence.

![La recherche part d'une bonne idée et marche vers le meilleur](img/recherche.svg)

Cette marche par six points en hexagone a été proposée par Ce Zhu, Xiao Lin et Lap-Pui Chau
en 2002. Elle va vite, mais elle a le défaut de tous les promeneurs dans le brouillard :
elle peut s'arrêter dans un creux qui n'est pas le fond. Trois précautions l'en gardent.

La première est de bien partir. Les objets sont en général plus grands que nos carrés, et un
carré bouge rarement tout autrement que ceux qui l'entourent. On essaie donc d'abord le
mouvement de ses voisins, celui de l'image entière, et l'immobilité ; et l'on part du
meilleur.

La seconde est de chercher d'abord dans une petite image.

![La même scène, de moitié en moitié](img/pyramide.svg)

Réduisons l'image de moitié, puis encore, puis encore. Un déplacement de quarante pixels n'en
fait plus que cinq. Là, on ne peut guère se perdre. La réponse, doublée, sert de point de
départ dans l'image au-dessus, qui la corrige un peu ; et ainsi d'étage en étage jusqu'à
l'image entière. Une cassette en demande six.

La troisième est de décourager les fantaisies. Sur un mur uni, tous les carrés se valent, et
le grain suffit à faire gagner n'importe lequel ; les vecteurs partiraient en tous sens. On
ajoute donc à la SAD une amende, d'autant plus forte que le mouvement proposé s'écarte de
celui des voisins. Un carré peut se distinguer, mais il lui faut une bonne raison.

### Entre deux pixels

Rien n'oblige un objet à avancer d'un nombre entier de pixels. On calcule donc aussi
l'image aux points intermédiaires, et la recherche finit parmi eux.

![La valeur entre deux pixels, d'après les six qui l'entourent](img/demi-pixel.svg)

C'est la courbe de la troisième partie, avec deux points de plus. Sur l'exemple, une crête
large de deux pixels, on voit ce qu'on y gagne : la moyenne des deux pixels du milieu dirait
90, et raboterait la crête ; la formule devine que, entre les deux, elle monte plus haut.

### NNEDI3, ou deviner d'après l'expérience

Revenons à l'image qu'on montrera. L'interpolation par une courbe regarde droit au-dessus et
droit au-dessous. Sur le bord oblique d'un toit, elle se trompe : au-dessus du pixel manquant
c'est encore le ciel, au-dessous c'est déjà le toit, et elle répond par une couleur qui n'est
ni l'un ni l'autre. Le bord devient un escalier. Un dessinateur verrait aussitôt où passe la
ligne, parce qu'il regarde aussi à gauche et à droite, et parce qu'il a vu des toits.

NNEDI3 fait à peu près cela. Kevin Stone, connu sous le nom de tritical, l'a écrit en 2010.

![Trente-deux avis, chacun pesé, donnent le pixel](img/reseau.svg)

Le mot **neurone** est ambitieux pour une chose fort simple. C'est une liste de 96
coefficients. On multiplie chaque pixel de la fenêtre par le sien, et l'on additionne. La
somme est grande quand la fenêtre ressemble au motif que dessinent les coefficients, et
petite dans le cas contraire. Un neurone est donc une question posée à l'image : « voit-on
ici un bord qui monte vers la droite ? » Chacun des trente-deux en pose deux. Par la
première, il dit si le cas le regarde ; par la seconde, ce qu'il propose. La réponse du
réseau est la moyenne des propositions, chacune pesée par la première réponse de son auteur.

Qui a choisi ces coefficients ? Personne, et c'est là le plus curieux. On a pris des images
dont on connaissait toutes les lignes, on en a caché une sur deux, on a demandé au réseau de
les retrouver, et l'on a corrigé un peu ses coefficients dans le sens qui diminuait l'erreur ;
puis on a recommencé, jusqu'à ne plus rien gagner. Cela s'appelle l'**apprentissage**. Kevin
Stone l'a fait une fois pour toutes. Les coefficients occupent un fichier de treize
mégaoctets et demi, et le programme n'a plus qu'à s'en servir.

Deux précautions encore. Avant d'interroger les neurones, on ramène la fenêtre à une clarté
et à un contraste convenus, qu'on rétablit ensuite : un toit reste un toit, à l'ombre comme
au soleil. Et l'on n'interroge pas le réseau pour tous les pixels. Un autre réseau, minuscule,
passe devant et reconnaît les endroits faciles, un mur, un ciel, où une formule ordinaire
répond aussi bien.

### Moyenner le long du mouvement

Nous avons d'un côté une image nette mais qui clignote, de l'autre des vecteurs. On va
chercher dans chaque image voisine le carré que désigne le vecteur, on l'amène ici, et l'on
refait la moyenne de tout à l'heure, avec les mêmes poids 1, 4, 6, 4 et 1.

![Avec le mouvement, trois fantômes n'en font plus qu'un, net](img/compensation.svg)

Tout est dans ce changement : on ne moyenne plus les mêmes points de l'écran, on moyenne les
mêmes points de la scène. Les quatre lettres sont réunies.

Il faut pourtant se méfier. Le vecteur peut être faux ; l'objet a pu tourner, ou se cacher.
La SAD le dit. On donne donc à chaque carré voisin un poids qui baisse à mesure que son écart
grandit.

![Le poids d'un carré baisse quand son écart grandit](img/confiance.svg)

Ce seuil de 640 s'entend pour un carré de huit pixels de côté, qui en contient soixante-quatre.
Il représente donc dix niveaux d'écart par pixel, en moyenne, sur les 255 possibles. Au-delà,
le voisin n'a plus voix au chapitre, et l'image se contente d'elle-même. Elle clignotera
peut-être un peu à cet endroit ; mieux vaut cela qu'un fantôme.

Il reste à recoller les carrés. Deux carrés voisins, qui n'ont pas reçu le même secours, n'ont
pas tout à fait la même clarté, et l'œil est impitoyable pour les damiers. On les fait donc se
recouvrir de moitié, chacun s'effaçant doucement devant l'autre.

![Les poids de deux carrés voisins, dont la somme vaut toujours un](img/recouvrement.svg)

Il en va de même de haut en bas, si bien que chaque pixel appartient à quatre carrés.

Un dernier cas. Le film change de plan : rien ne ressemble plus à rien, et il serait absurde
de moyenner un salon avec un jardin. Quand plus d'un tiers des carrés n'ont pas trouvé de
ressemblance convenable, le programme conclut à un **changement de scène**, et ne regarde pas
au-delà.

Il est enfin un cas où toute cette peine est perdue. Qu'un objet descende d'exactement une ligne
d'une trame à la suivante. La nouvelle trame relève les lignes que la première avait sautées ;
mais l'objet s'est décalé d'autant, et elle relève sur lui les mêmes points. Les images voisines
ignorent alors exactement ce que nous ignorons, et l'on n'emprunte rien à qui manque de la même
chose que soi. Didée appelait cela le trou noir du désentrelacement. Il ne reste qu'à s'en
remettre à NNEDI3, qui devine. Aucun désentrelaceur n'y échappe, car la lacune n'est pas dans la
méthode ; elle est dans le film.

### Raviver

Le bord de la table a maintenant la même force dans toutes les images, mais c'est la moitié
de la sienne : 50 au lieu de 100. Les photographes connaissent le remède sous le nom de
**masque flou**. On fabrique une version floue de l'image, et on la retranche de l'image : ce
qui reste, c'est justement ce que le flou avait fait perdre, le détail. On l'ajoute alors à
l'image, une fois et demie.

![Le contour adouci, ravivé, puis borné](img/raviver.svg)

Le bord de la table remonte ainsi de 50 à 79. On retire ensuite de la correction ce qu'elle a
de trop étendu : si toute une région s'est éclaircie, ce n'était pas du détail. Il redescend à
75.

### Borner

Le réaffûtage ne sait pas s'arrêter. En renforçant le trait sombre, il a éclairci le mur qui
le touche : de 205, le voici à 228, un liseré clair que personne n'a jamais filmé. Où mettre
la limite ? La caméra a vu ce point dans l'image présente ; elle l'a vu, à une autre place,
dans la précédente et dans la suivante. On retient la plus petite et la plus grande de ces
trois valeurs, et l'on interdit au pixel d'en sortir. Pour le mur, c'était 205 chaque fois ;
il y revient, et le liseré a disparu. La limite n'est donc pas une constante que quelqu'un
aurait choisie : c'est l'image elle-même qui la fixe, point par point.

On voit par là que la moyenne était le chemin, et non le but. Le but, disait Didée, est de finir
sur des valeurs qui existent bel et bien, dans l'image présente, dans la précédente ou dans la
suivante.

### Apaiser

Il reste un peu de grain, et le réaffûtage a pu en réveiller. Une seconde moyenne le long du
mouvement l'emporte, plus courte, sur trois images, et plus méfiante : son seuil est de 256, soit
quatre niveaux par pixel. Les parts y sont égales, et cette fois c'est sans inconvénient ;
l'alternance est déjà éteinte, il ne s'agit plus que de nettoyer. Puis on répare une seconde
fois, comme on l'a fait plus haut, en comparant à l'image de NNEDI3. Le bord de la table garde les
trois quarts de sa force, et il les garde dans toutes les images. C'est moins que la vérité ;
c'est le prix d'un trait qui ne clignote plus.

### Le cœur, en sept lignes

En janvier 2011, quand le script de -Vit- eut dépassé mille lignes, Didée s'amusa à écrire ce qui
en faisait le cœur. Il lui en fallut sept.

    i  = last
    b  = i.bob(.0,.5)
    t  = b.temporalsoften(1,255,255,25,2).merge(b,0.25)
    s1 = t.blur(1.4).blur(1.4).merge(t,0.25).msuper()
    s2 = b.msuper(levels=1)
    b.mdegrain1(s2,s1.manalyse(isb=true),s1.manalyse(isb=false)).merge(b,0.25)
    sharpen(.2,.8).repair(b,1)

On peut ignorer la langue d'AviSynth, et y reconnaître pourtant tout ce chapitre. La deuxième
ligne complète les trames : c'est le `bob`. La troisième en fait la moyenne dans le temps ;
`temporalsoften` donne des parts égales à trois images, `merge` y rajoute un quart de celle du
milieu, et cela fait 1, 2, 1 : voilà le T et le G. La quatrième adoucit cette moyenne, et c'est
dans l'image ainsi préparée que `manalyse`, deux lignes plus bas, cherche le mouvement, vers
l'arrière puis vers l'avant : voilà le M. Sur la même ligne, `mdegrain1` prend les deux voisines le
long de ce mouvement et les mêle à l'image de départ : voilà le C, à qui le même `merge` rend ses
poids. La dernière ravive, puis borne. Rien n'y manque que les précautions ; il est vrai qu'elles
occupent les mille autres lignes.

## 5. Les réglages

QTGMC a quatre-vingt-neuf réglages. Ce nombre effraie, et il ne devrait pas : presque tous ne
servent qu'à celui qui a compris un défaut et veut le corriger. On en touche d'ordinaire
trois ou quatre.

### Ceux qu'on touche

**`Preset`** choisit tous les autres d'un coup. Il y en a onze, de *Placebo*, le plus
scrupuleux, à *Draft*, le plus pressé. En descendant, la recherche du mouvement s'abrège, le
réseau de NNEDI3 rétrécit, les moyennes portent sur moins d'images. *Slower* est le choix
ordinaire. *Draft* va plus de dix fois plus vite, et sert à vérifier qu'une commande est juste
avant de la lancer pour de bon.

**`TFF`** dit laquelle des deux trames a été filmée la première : `True` si c'est celle du
haut (*top field first*). Le programme ne peut pas le deviner, mais l'œil n'hésite pas. Si
l'on s'est trompé, les trames défilent dans le désordre, et tout ce qui bouge tremble,
avançant et reculant tour à tour. On essaie donc l'autre valeur.

**`Sharpness`** règle la force du réaffûtage. À 1, sa valeur ordinaire, on rend ce que la
moyenne a pâli. Didée avait choisi la dose pour le détail immobile, celui qui perd le plus ; sur ce
qui bouge, elle est parfois un peu forte, et l'on descend alors vers 0,5. À 0, on ne ravive pas.

**`ThSCD1`** est l'écart au-delà duquel un carré passe pour avoir changé, et c'est lui qui
décide des changements de scène. Le bruit d'une vieille cassette suffit parfois à le
dépasser : le programme croit alors voir un nouveau plan, et cesse de moyenner. L'image se met
à alterner entre le net et le mou. On le relève alors de 180 à 300.

### Le bruit, et les ondes

La moyenne le long du mouvement débruite un peu. Quand cela ne suffit pas, `EZDenoise` enlève
le bruit avant tout le reste. La manière mérite qu'on s'y arrête, car elle ne ressemble à
aucune de celles qu'on a vues.

Joseph Fourier, en étudiant la chaleur, a soutenu que toute courbe est une somme d'ondes
régulières, les unes lentes, les autres rapides, chacune avec sa force. Il a fallu du temps
aux géomètres pour dire à quelles courbes cela s'applique ; mais un morceau d'image, qui n'a
qu'un nombre fini de pixels, obéit à la règle sans exception. Or l'image et le bruit n'y
obéissent pas de la même façon. L'image tient presque entière dans quelques ondes, qui sont
fortes. Le bruit, qui n'a aucun ordre, se répand sur toutes, et n'en rend aucune bien forte.

![Un signal bruité, les ondes qui le composent, et ce qu'il reste sans les plus faibles](img/ondes.svg)

On passe donc du morceau d'image à ses ondes, on retire à chacune ce que le bruit a dû lui
donner, et l'on revient à l'image. Le procédé porte le nom de Norbert Wiener. Quant au
passage lui-même, il coûterait fort cher si on le faisait comme on l'explique ; on le doit à
une manière d'ordonner les additions que Gauss, encore lui, avait trouvée en 1805, sans la
publier, et que
James Cooley et John Tukey ont redécouverte en 1965. C'est la **transformée de Fourier
rapide**. Elle travaille aujourd'hui dans nos téléphones, dans l'imagerie médicale et dans la
musique en ligne, et presque personne ne connaît son nom.

`EZKeepGrain` fait le contraire. Il met le grain de côté avant les moyennes et le rend à la
fin, pour ceux qui trouvent qu'une image sans grain ne ressemble plus à un film.

### Suivre les contours

NNEDI3 devine d'après l'expérience. Un autre programme de Kevin Stone, EEDI3, raisonne. Entre
la ligne du dessus et celle du dessous, il cherche quels pixels se correspondent en oblique,
et il interpole le long de cette correspondance.

![Droit de haut en bas, le contour devient flou ; en oblique, il reste net](img/contour.svg)

Pour que les liens ne s'embrouillent pas, il les choisit tous ensemble, d'un bout à l'autre de
la ligne : une correspondance qui ne s'accorde pas avec celle d'à côté coûte cher, et c'est le
total qu'on rend le plus petit possible. On l'emploie par `EdiMode=EEDI3`, ou avec NNEDI3 par
`EdiMode=EEDI3+NNEDI3`. Il est plus lent, et ne vaut la peine que si des contours obliques
gênent encore.

### Rester fidèle aux lignes relevées

La caméra a relevé une ligne sur deux, et QTGMC les moyenne avec les autres. Elles ne sont donc
plus tout à fait celles de la cassette. Didée l'a voulu ainsi, et y voyait la force de sa
méthode : qui s'interdit de toucher à ces lignes doit être sûr de chaque vecteur, qui se le
permet peut être moins savant. Mais on peut le regretter. `SourceMatch` les en rapproche. Il
compare le résultat aux trames d'origine, mesure l'erreur, l'ajoute à la source avec le signe
contraire, et recommence. Un tireur ne fait pas autrement qui, voyant ses balles porter trop à
droite, vise un peu à gauche. `Lossless` va plus loin, et remet les lignes d'origine telles
quelles.

On voudrait aller plus loin encore : ne jamais toucher à ces lignes, et ne refaire que celles
qui manquent. Didée l'avait essayé avant TempGaussMC, dans un script nommé MCBob, puis
abandonné. Nous l'avons essayé après lui. Les nombres deviennent meilleurs, l'image non, car
une ligne mal placée entre deux lignes exactes se voit bien plus qu'un léger flou. Cette
histoire, celle de nos autres essais, et ce qu'on peut dire des réseaux de neurones, sont
racontés à part, dans [Ce que nous avons essayé](essais.md).

### Et si la vidéo n'est pas entrelacée ?

On appelle **progressive** une vidéo dont chaque image a été prise d'un seul coup, toutes ses
lignes ensemble, comme au cinéma. Il n'y a rien à y désentrelacer, et le plus sage est de ne
pas y toucher : traitée comme une vidéo entrelacée, elle perdrait à chaque image la moitié de
ses lignes, qu'il faudrait réinventer. Aussi le programme refuse-t-il de partir quand le
fichier ne s'annonce pas entrelacé et qu'on ne lui a pas donné `TFF`.

Il arrive pourtant qu'une vidéo progressive scintille, parce qu'on l'a mal désentrelacée
autrefois, ou réduite sans soin. QTGMC sait l'apaiser, et c'est le rôle d'`InputType`. À 1, il
garde toutes les lignes ; il ne fait que moyenner, raviver et borner, et le scintillement
s'atténue. Il ne s'éteint pas tout à fait, car il n'y a plus deux sortes de trames dont les
erreurs se contrarient. À 2, il se méfie en outre d'une ligne sur deux, et la redemande à
NNEDI3 là où l'image s'accorde mal avec sa voisine ; à 3, il fait de même en se méfiant des
autres lignes. Dans les trois cas, le nombre d'images ne change pas.

Il reste un cas qui n'est pas de son ressort. Un film de cinéma, une fois passé à la
télévision, est parfois rangé de travers : la première moitié d'une image y voyage avec la
seconde moitié de sa voisine. On y voit des peignes, et pourtant rien n'est perdu ; il suffit
de remarier les moitiés. Un désentrelaceur réinventerait des lignes qu'on possède déjà. C'est
l'affaire d'un autre outil, le filtre `fieldmatch` de ffmpeg. Et quand on ne sait pas ce qu'on
a sous les yeux, ffmpeg fait le compte des images de chaque sorte :

    ffmpeg -i film.avi -vf idet -an -f null -

### Les autres

`FPSDivisor=2` ne garde qu'une image sur deux, pour un film à vingt-cinq images par seconde ;
`ShutterBlur` y ajoute alors un peu de flou le long du mouvement, comme l'aurait fait une
caméra plus lente. Une option n'appartient qu'à ce programme : `--scene-cuts`, pour les vidéos
montées. Elle empêche la moyenne de cinq images, celle qui prépare la recherche, de mêler deux
plans. Une caméra qui tremble la trompe, car une forte secousse ressemble à une coupe.

## 6. Comment le programme est fait

Jusqu'ici nous avons parlé de ce qu'il faut calculer. Il reste à dire comment on le calcule
sans y passer la nuit, et comment on s'assure de ne pas s'être trompé.

### Au milieu d'un tuyau

Le programme ne sait ni lire une cassette numérisée, ni enregistrer un film. ffmpeg, que
Fabrice Bellard a commencé en 2000, le fait très bien. Quand on demande
`qtgmc cassette.avi cassette-50p.mp4`, notre programme en lance donc deux : l'un lit la vidéo et
envoie les images, l'autre les reçoit désentrelacées et les enregistre. Les trois travaillent en
même temps, branchés bout à bout, comme des tuyaux.

![ffmpeg lit, qtgmc désentrelace, ffmpeg enregistre](img/tube.svg)

Ces **tubes** ont été imaginés par Doug McIlroy et écrits par Ken Thompson pour Unix, en 1973.
Il n'y circule que des images toutes nues : quelques mots d'en-tête pour dire la largeur, la
hauteur et la cadence, puis les pixels, à la file. C'est le format **y4m**. Le son, qui n'a rien
à faire chez nous, prend un autre chemin : le second ffmpeg va le chercher lui-même dans la vidéo
d'origine. Et rien n'empêche de poser les tuyaux de ses mains, pour mettre un autre programme à la
place de l'un des deux.

Comme rien n'est écrit en chemin, il n'y a pas de fichier énorme à ranger ; mais on ne peut
pas revenir en arrière. Le programme garde donc en mémoire une fenêtre d'images autour de
celle qu'il calcule, et oublie les plus anciennes à mesure qu'il avance. Un film de deux
heures ne lui demande pas plus de mémoire qu'un film de deux minutes.

### Ne calculer que ce qu'on demande

On pourrait faire passer tout le film dans la première étape, puis tout le film dans la
seconde. Il faudrait garder à chaque fois le film entier. On fait l'inverse : on part de la
fin.

![La demande remonte la chaîne, l'image la redescend](img/paresse.svg)

Pour rendre l'image 7, la dernière étape a besoin des images 6, 7 et 8 de l'étape précédente ;
elle les demande. Celle-ci en demande à son tour à celle d'avant, et la demande remonte ainsi
jusqu'à la source. Chaque étape garde quelque temps ce qu'elle a fait, car on le lui
redemandera : l'image 8 aura besoin presque des mêmes. Les programmeurs appellent cela
l'évaluation **paresseuse**, et c'est un compliment. AviSynth, de Ben Rudiak-Gould, travaillait
déjà ainsi, et VapourSynth, de Fredrik Mellbin, en a hérité.

### Plusieurs ouvriers

Un processeur d'aujourd'hui contient plusieurs calculateurs, qu'on appelle des **cœurs**. On
donne donc plusieurs images à faire à la fois, chacun la sienne. Quand l'un a besoin d'une
image qu'un autre est en train de calculer, il l'attend ; cela vaut mieux que de la refaire.

On croirait que quatre ouvriers vont quatre fois plus vite qu'un seul. Ils vont moins vite que
cela, et la raison en est instructive. Les pixels habitent la **mémoire**, qui est loin du
processeur ; ils font le voyage à l'aller, puis au retour, et les ouvriers se partagent une
seule route. Une addition prend moins de temps que le trajet du nombre qu'on additionne.

Voilà pourquoi une bonne part du soin apporté à ce programme consiste, non pas à calculer plus
vite, mais à voyager moins. On fait en un seul passage ce qui en demandait trois. On traite
l'image par bandes assez petites pour tenir tout entières dans la réserve que le processeur
garde près de lui, le **cache**. On se partage une image que personne ne modifie, plutôt que
d'en donner une copie à chacun.

### Trente-deux pixels d'un coup

Les processeurs savent faire la même opération sur trente-deux octets à la fois, pourvu
qu'elle soit la même pour tous.

![Trente-deux instructions, ou une seule](img/vectoriel.svg)

On appelle ces calculs **vectoriels**, à ne pas confondre avec les vecteurs de mouvement. Ils
se prêtent à merveille aux images, où l'on fait la même chose partout. Mais ils demandent de
renoncer aux « si » : quand un pixel veut une addition et son voisin une soustraction, il faut
faire les deux pour tous, puis choisir.

Tous les processeurs n'ont pas les mêmes instructions. Le programme regarde au démarrage sur
quelle machine il est, et prend le chemin qui convient. Le même fichier fonctionne ainsi avec
un processeur d'il y a vingt ans et avec un processeur neuf ; il est seulement plus lent avec
le premier.

Les Mac récents, comme les téléphones, ont un processeur d'une autre famille, l'**ARM**, qui ne
parle pas la langue de ceux d'Intel. Ce n'est pas un obstacle. Un programme s'écrit une fois,
dans un langage fait pour des humains, puis une machine le traduit dans les instructions du
processeur : on dit qu'elle le **compile**. On compile donc le même texte pour l'un et pour
l'autre. Seuls les calculs vectoriels s'écrivent à part pour chacun, car leurs instructions ne
se correspondent pas une à une ; c'est peu de chose, et les images sont les mêmes à l'octet
près. L'histoire de ce travail est dans [`arm.md`](arm.md).

### La carte graphique

Presque tous les ordinateurs contiennent un second calculateur, la **puce graphique**, conçue pour
dessiner les jeux. Il ne ressemble pas au premier. Le processeur est un petit groupe d'artisans, à
qui l'on peut confier un travail où chaque geste dépend du précédent. La puce graphique est une
foule : des centaines d'ouvriers lents, qui font tous le même geste au même moment. Donnez-leur cent
mille pixels qui ne se doivent rien, la foule l'emporte. Demandez-leur de suivre un chemin où chaque
pas dépend du dernier, et presque tous attendront.

Notre chaîne contient les deux sortes de travail. NNEDI3 devine chaque pixel à part, sans rien
demander aux autres : c'est l'affaire de la foule. La recherche de proche en proche va d'un carré au
suivant, et chacun part de ce que le précédent a trouvé : c'est celle de l'artisan. Avec le réglage
`opencl=True`, le programme partage ainsi, et les deux travaillent en même temps. Il ne le fait que
pour les vidéos de huit bits ; pour les autres, l'artisan garde tout.
[OpenCL](https://www.khronos.org/opencl/) est la langue commune à toutes ces puces ; Apple l'a
proposée en 2008.

Reste à savoir si la foule arrondit comme l'artisan, et la section suivante dira pourquoi cela
compte. On l'y a obligée. Et comme promettre n'est pas tenir, le programme lui fait passer un examen
avant de lui confier le film : qu'elle se trompe d'un seul pixel, et le processeur garde tout pour
lui. Le reste de l'histoire est dans [`carte-graphique.md`](carte-graphique.md).

### Le même résultat, à l'octet près

Ce programme promet de rendre les mêmes images que les scripts d'origine. Non pas des images
semblables : les mêmes nombres, dans toutes les cases de toutes les images. C'est une promesse
plus difficile à tenir qu'il ne paraît.

Un ordinateur ne garde d'un nombre à virgule que ses premiers chiffres, et il arrondit après
chaque opération. Supposons qu'il n'en garde que trois, et qu'il ait à additionner 1,00, puis
0,004, puis encore 0,004. La première somme fait 1,004, qu'il arrondit à 1,00 ; la seconde de
même ; il répond 1,00. Commençons au contraire par les deux petits : 0,008, puis 1,008,
qu'il arrondit à 1,01. Les mêmes nombres, additionnés dans un autre ordre, ne font pas la même
somme.

La différence est infime. Mais il suffit qu'elle fasse passer un pixel de 100 à 101 pour
qu'un carré en préfère un autre, que le vecteur change, et que tout un morceau d'image
diffère. Il a donc fallu refaire les opérations des programmes d'origine dans le même ordre,
avec les mêmes arrondis, et parfois avec les mêmes maladresses. Il arrive que le processeur
lui-même réponde par une approximation, propre à son fabricant ; sur une autre machine, le
programme refait par le calcul la réponse du premier.

### Comment sait-on que c'est juste ?

On ne le sait pas par le raisonnement, on le vérifie. On fait traiter les mêmes vidéos par les
scripts d'origine et par ce programme, en plus de quatre cents essais qui font varier les
réglages, et l'on compare les fichiers octet par octet. Un seul écart, et l'essai est manqué.

Encore faut-il que les essais soient bons. Un juge qui acquitte tout le monde ne se trompe
jamais sur les innocents. On a donc introduit dans le programme trente fautes, exprès, l'une
après l'autre, pour s'assurer que chacune était vue. Et comme on n'a pas sous la main les
ordinateurs d'il y a vingt ans, on les fait imiter par un programme d'Intel, qui s'arrête à la
première instruction qu'ils n'auraient pas comprise.

Restent les questions qu'on n'a pas eu l'idée de poser. Tous les essais portaient sur une
vidéo de 688 pixels de large. Or le programme se trompait sur quelques carrés, au bord droit
des vidéos de 718 pixels ; personne ne l'avait vu, puisque personne n'y avait pensé. On confie
donc aussi les essais au hasard. Un petit programme tire au sort une vidéo et des réglages,
bons ou mauvais, les donne aux deux, et compare. Le hasard n'a pas d'idées reçues : il a trouvé
en quelques minutes une demi-douzaine de défauts que les essais choisis avaient tous manqués.
On les a corrigés, et il n'en trouve plus en plusieurs milliers d'essais. Ce que le programme
ne sait pas faire, et ce qu'il fait exprès autrement, est écrit dans [`ecarts.md`](ecarts.md).

Il fallait enfin que chacun puisse s'en assurer chez soi, sans installer les scripts d'origine.
Le dépôt sait donc dessiner quatre petits films, toujours les mêmes, et garde l'empreinte des
images qu'on doit en tirer de cinquante façons : huit caractères calculés sur tous leurs octets,
et qui changent du tout au tout si un seul pixel diffère. Une commande suffit, `cargo test`, et
GitHub la relance sur cinq sortes de machines à chaque changement du programme.

## 7. Où trouver chaque notion

Celui qui veut lire le programme commencera par `chain`, dans `src/qtgmc.rs` : c'est la chaîne
de la deuxième partie, dans l'ordre, une étape après l'autre. Chaque étape a son fichier dans le
dossier `src/qtgmc`, et l'on y trouve ce qu'elle fait et pourquoi. Les calculs eux-mêmes, qu'on
n'ouvrira que par curiosité, sont dans les autres fichiers.

| Ce que c'est | Dans le code | Le réglage qui s'en occupe |
|---|---|---|
| Doubler les lignes | `rough` dans `src/qtgmc/interpolate.rs`, puis `src/fmtc/bob.rs` | |
| Les moyennes 1, 4, 6, 4, 1 : le T et le G | `binomial` dans `src/qtgmc/smooth.rs` ; `binomial0` et `binomial1` dans `src/fused.rs` | `TR0`, `TR1` |
| La réparation | `mend` dans `src/qtgmc/smooth.rs` ; `src/vs/kobsf.rs` | `Rep0`, `Rep1`, `Rep2` |
| L'image faite pour chercher | `search_clip` dans `src/qtgmc/motion.rs` | `SrchClipPP` |
| La ressemblance de deux carrés | `src/mvtools/sad.rs` | `DCT` |
| La recherche du mouvement : le M | `src/mvtools/analyse.rs`, `src/mvtools/search.rs` et le dossier `search` | `Search`, `BlockSize`, `Overlap`, `ChromaMotion` |
| La pyramide, les demi-pixels | `src/mvtools/pyramid.rs`, `src/mvtools/subpel.rs` | `SubPel`, `SubPelInterp` |
| Refaire l'image avec soin | `interpolate` dans `src/qtgmc/interpolate.rs` | `EdiMode`, `ChromaEdi` |
| NNEDI3 | `src/nnedi3.rs`, puis `screen.rs` et `predict.rs` dans son dossier | `NNSize`, `NNeurons`, `EdiQual` |
| EEDI3 | `src/eedi3.rs`, puis `path.rs` et `check.rs` dans son dossier | `EdiMaxD` |
| La moyenne le long du mouvement : le C | `src/mvtools/degrain.rs`, `src/mvtools/overlap.rs`, `src/mvtools/strips.rs` | `TR1`, `TR2`, `ThSAD1`, `ThSAD2` |
| Les changements de scène | `usable` dans `src/mvtools/vectors.rs` | `ThSCD1`, `ThSCD2` |
| Raviver | `revive` dans `src/qtgmc/sharpen.rs` ; `resharp` dans `src/fused.rs` | `Sharpness`, `SMode`, `Sbb` |
| Borner | `Limit` dans `src/qtgmc/sharpen.rs` ; `temporal_clamp` dans `src/fused.rs` | `SLMode`, `SLRad`, `SOvs` |
| Mesurer le bruit, l'ôter, en rendre | `src/qtgmc/noise.rs` | `NoiseProcess`, `EZDenoise`, `NoiseRestore` |
| Retirer le bruit des ondes | `src/fft3dfilter.rs`, puis `blocks.rs` et `wiener.rs` dans son dossier ; `src/dfttest.rs` | `Denoiser`, `Sigma` |
| Les ondes de Fourier | `src/fftw.rs`, puis `dft.rs` et `dct.rs` dans son dossier | |
| Les vidéos progressives | `keep_progressive` dans `src/qtgmc/interpolate.rs` | `InputType`, `ProgSADMask` |
| Se rapprocher des trames d'origine | `src/qtgmc/source_match.rs` | `SourceMatch`, `Lossless` |
| Ce que valent les réglages qu'on ne donne pas | les tableaux de `src/qtgmc/settings.rs` | `Preset` |
| Chaque réglage, en une phrase | `src/qtgmc/params.rs` | tous |
| Ne calculer que ce qu'on demande | `src/clip.rs`, puis `node.rs` et `render.rs` dans son dossier | |
| Les tubes et leur fenêtre | `src/ffmpeg.rs`, `src/stream.rs`, `src/y4m.rs` | |
| Trente-deux pixels d'un coup | `src/simd.rs`, les fichiers `avx2.rs`, `lanes.rs`, `x86.rs` et `neon.rs` | |
| La carte graphique | `src/nnedi3/gpu.rs` et `src/nnedi3/kernels.cl`, puis `src/opencl.rs` | `opencl`, `device` |

Le détail de chaque opération, avec les mesures et les essais manqués, est dans
[`pipeline-qtgmc.md`](pipeline-qtgmc.md) ; l'arithmétique de NNEDI3, dans
[`znedi3-port.md`](znedi3-port.md), celle d'EEDI3, dans [`eedi3-port.md`](eedi3-port.md), et ce qu'il
a fallu découvrir des deux débruiteurs, dans [`debruiteurs.md`](debruiteurs.md).

## 8. Ceux à qui l'on doit tout cela

Presque rien n'est né ici. Ce programme récrit le travail de gens qui l'ont donné, souvent
sous un simple pseudonyme.

**La méthode** est de Didée, dans TempGaussMC, publié sur doom9 le 16 mai 2008, après une première
manière, MCBob, d'octobre 2006. -Vit- en a tiré QTGMC, publié au même endroit le 5 août 2010.
HolyWu l'a transposé en Python pour VapourSynth, dans havsfunc, qui est le modèle suivi ici.

**La recherche du mouvement** vient de MVTools, commencé par Manao, longtemps mené par
A. G. Balakhnin, dit Fizick, enrichi par les auteurs de SVP, et porté sous VapourSynth par
dubhater. La marche en hexagone est de Zhu, Lin et Chau. Une partie de sa vitesse, dans ce
programme, doit ses idées à x264, commencé par Laurent Aimar et mené par Loren Merritt.

**Les interpolations** sont de Kevin Stone, dit tritical : NNEDI3, EEDI3, ainsi que dfttest,
l'un des deux débruiteurs. znedi3, de sekrit-twc, est la version rapide du premier dont on
suit ici l'arithmétique. L'autre débruiteur, FFT3DFilter, est de Fizick, repris par Yusuke
Nakamura et Fredrik Mellbin. Tous deux s'appuient sur FFTW, de Matteo Frigo et Steven Johnson.

**Les petits outils**, qu'on oublie toujours : RemoveGrain et Repair viennent de Rainer
Wittmann, dit Kassandro, et la version qu'on suit ici est de Laurent de Soras, comme fmtconv ;
zimg est de sekrit-twc. Laurent de Soras a aussi eu part à EEDI3.

**Les ateliers** où tout cela s'assemble : AviSynth, de Ben Rudiak-Gould et de ses
successeurs, et VapourSynth, de Fredrik Mellbin.

Et plus loin en arrière : Fritz Schröter et Randall Ballard pour l'entrelacement, Georges
Valensi pour la luma et la chroma, Abraham de Moivre, Gauss et Laplace pour la cloche, Georges
Matheron et Jean Serra pour la morphologie, Edwin Catmull et Raphael Rom pour la courbe, Joseph
Fourier, Gauss encore, James Cooley et John Tukey pour les ondes, Norbert Wiener pour la manière
d'en ôter le bruit, David Elliott pour l'une des fonctions de NNEDI3, Doug McIlroy et Ken Thompson
pour les tubes, Fabrice Bellard et ceux qui l'ont suivi pour ffmpeg.

Les licences de chacun de ces programmes sont rappelées dans les [crédits](../CREDITS.md). Les
auteurs sont ceux que nomment les programmes eux-mêmes ; les autres noms et les dates se
vérifient ici :

- l'entrelacement, dans [Definition Magazine](https://definitionmagazine.com/?p=874) ;
- la luma et la chroma, à l'article [Georges Valensi](https://en.wikipedia.org/wiki/Georges_Valensi)
  de Wikipédia ;
- la cloche, à l'article [loi normale](https://en.wikipedia.org/wiki/Normal_distribution#History)
  de Wikipédia, en anglais ; et le mot de Lippmann, dans le *Calcul des probabilités* de Poincaré
  (1912, page 171), que cite [Wikiquote](https://en.wikiquote.org/wiki/Henri_Poincar%C3%A9) ;
- la morphologie, racontée par
  [Matheron et Serra](https://people.cmm.minesparis.psl.eu/users/serra/pdf/birth_of_mm.pdf) ;
- la courbe de [Catmull et Rom](https://mathworld.wolfram.com/Catmull-RomSpline.html), dans
  MathWorld ;
- la recherche en hexagone, dans la
  [bibliographie dblp](https://dblp.dagstuhl.de/rec/journals/tcsv/ZhuLC02.html) ;
- la [transformée de Fourier rapide](https://en.wikipedia.org/wiki/Fast_Fourier_transform),
  dans Wikipédia ;
- la fonction de [David Elliott](https://drum.lib.umd.edu/items/edc27f35-f07d-484a-806b-95424def5b85),
  un rapport de l'université du Maryland, 1993 ;
- les tubes, dans
  [l'histoire d'Unix](https://cseweb.ucsd.edu/~ricko/CSE80/Evolution_Unix_hist.html) ;
- [ffmpeg](https://en.wikipedia.org/wiki/FFmpeg#Project_history), dans Wikipédia ;
- ce que Didée a dit de sa méthode, dans
  [le fil de doom9 où elle est née](https://forum.doom9.org/archive/index.php/t-133826.html), en
  2008 : pourquoi une image à part pour chercher, pourquoi l'adoucir, le trou noir, le but du
  bornage ;
- la première annonce de QTGMC, et ce que Didée y a répondu, dans
  [un second fil](https://forum.doom9.org/archive/index.php/t-156028.html) : les poids et le flou,
  le 3 novembre 2010, la dose du réaffûtage, le 14, les sept lignes, le 25 janvier 2011 ;
- le Q, qu'orchid a retrouvé écrit en toutes lettres dans la première annonce de -Vit-, dans
  [un troisième](https://forum.doom9.org/archive/index.php/t-187077.html), le 25 août 2026.

## 9. Lexique

- **ARM** : la famille de processeurs des Mac récents et des téléphones, qui a sa propre langue.
- **Bit** : un chiffre qui vaut 0 ou 1. Huit bits font un octet.
- **Bob** : doubler les lignes de chaque trame pour en faire une image entière. On passe de
  vingt-cinq images par seconde à cinquante.
- **Bruit**, grain : l'erreur que chaque pixel commet pour son compte, différente d'une image à
  l'autre.
- **Cache** : la petite réserve de mémoire que le processeur garde près de lui.
- **Changement de scène** : le moment où le film passe d'un plan à un autre, et où les images
  voisines ne sont plus d'aucun secours.
- **Chroma** : les deux nombres qui disent la couleur d'un pixel, sans sa clarté.
- **Cloche de Gauss** : la courbe haute au milieu, basse aux deux bouts, selon laquelle QTGMC pèse
  les images qu'il mélange. C'est aussi celle des erreurs de mesure.
- **Compenser le mouvement** : aller prendre un morceau d'image à son ancienne place pour le
  poser à la nouvelle.
- **Compiler** : traduire un programme, écrit pour des humains, dans les instructions d'un
  processeur.
- **Désentrelacer** : rendre une image entière pour chaque trame.
- **Entrelacement** : l'usage de relever et d'afficher les lignes une sur deux.
- **Filtre** : toute opération qui prend une image et en rend une autre.
- **Interpoler** : deviner une valeur entre deux valeurs connues.
- **Luma** : le nombre qui dit la clarté d'un pixel.
- **Octet** : une case de mémoire, qui contient un nombre de 0 à 255.
- **Peigne** : les franges horizontales qu'on voit quand deux trames d'instants différents sont
  réunies.
- **Pixel** : un petit carré uni de l'image.
- **Poids** : le nombre de voix qu'on donne à chacun dans une moyenne.
- **Progressive** : se dit d'une vidéo dont chaque image a été prise d'un seul coup.
- **Puce graphique** : le second calculateur d'un ordinateur, une foule de petits processeurs qui
  font tous le même geste. Quand elle a sa propre mémoire, on parle plutôt de carte.
- **Réaffûter**, raviver : renforcer les détails fins.
- **Réseau de neurones** : un ensemble de questions posées à un morceau d'image, dont les
  coefficients ont été réglés sur des exemples.
- **SAD** : la somme des écarts entre deux carrés, sans leur signe. Petite, elle dit que les
  carrés se ressemblent.
- **Seuil** : la valeur au-delà de laquelle on change de conduite.
- **TGMC** : *temporal*, *Gauss*, *motion compensated*, la méthode de Didée : une moyenne dans le
  temps, pesée selon une cloche, une fois le mouvement compensé. Le Q ajouté par -Vit- est celui de
  *quick*, rapide.
- **Trame** : la moitié d'une image, une ligne sur deux, relevée en un instant.
- **Tube** : le lien par lequel un programme envoie ce qu'il produit à un autre.
- **Vecteur** : le déplacement d'un carré, tant de pixels vers la droite, tant vers le bas.
- **Vectoriel** : se dit d'un calcul fait sur plusieurs nombres à la fois.
- **y4m** : un format de vidéo sans compression, fait pour passer d'un programme à un autre.
