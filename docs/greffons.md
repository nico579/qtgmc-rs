# qtgmc dans un autre programme

Le programme `qtgmc` se suffit : il prend une vidéo et en rend une autre. Mais on travaille souvent
ailleurs, dans un logiciel de montage ou dans un script, et l'on voudrait y trouver QTGMC sans
fabriquer d'abord un gros fichier intermédiaire. C'est le rôle d'un **greffon** : une bibliothèque
qu'un autre programme, son **hôte**, charge dans sa propre mémoire et appelle quand il en a besoin.

Le nôtre est un seul fichier. Il s'appelle `QTGMC.ofx` pour les logiciels de montage, `qtgmc_rs.dll`
(`.so` sous Linux, `.dylib` sous macOS) pour AviSynth+ et VapourSynth, `qtgmc.vdf` pour VirtualDub,
mais on peut comparer les trois : ce sont les mêmes octets. Il a une porte par famille d'hôtes, et
chacun cherche la sienne par son nom, sans voir les autres. Derrière, il n'y a qu'un moteur, celui
du programme. Où ranger ce fichier et comment l'appeler, le [README](../README.fr.md) le dit ; voici
comment il travaille, ce qui le gêne, et comment on sait que ses images sont justes.

## Qui mène le film

Le programme mène son film lui-même. Il sait ce qui vient, lit la source d'avance, et partage le
travail entre les cœurs du processeur. Chez un hôte, les rôles s'inversent. C'est lui qui demande
l'image 1 200, puis la 1 201, ou bien la 37 si l'on a cliqué ailleurs sur la barre de temps ; et
c'est à lui qu'il faut demander celles de la source. Deux difficultés en découlent, que règle le
moteur commun ([`src/hosted.rs`](../src/hosted.rs)).

La première est qu'une image de QTGMC ne vient pas d'une seule image de la source : il en regarde
plusieurs, avant et après. Les hôtes veulent savoir d'avance lesquelles, et cela dépend des réglages
de bien des façons. Plutôt que de le calculer, on regarde faire : la chaîne est montée une fois sur
de minuscules images grises, et l'on note celles qu'elle va lire. Avec les réglages ordinaires, elle
regarde trois images de part et d'autre.

La seconde est qu'une image se calcule tout entière sur un seul cœur. Un hôte qui attend une réponse
avant de poser la question suivante laisserait dormir les autres. Alors, dès que deux demandes se
suivent, on parie que la troisième suivra aussi, et l'on prend de l'avance. Si l'hôte saute
ailleurs, le pari est perdu : ce qui était lancé s'arrête, et l'avance ne reprend que lorsque le
film se remet à défiler. Quel que soit l'ordre des demandes, les images sont les mêmes ; seul le
temps change.

## La mémoire, et le 4K

Un greffon vit dans la mémoire d'un autre. S'il en prend trop, ce n'est pas lui qui tombe, c'est son
hôte, avec le travail en cours. C'est arrivé : un lecteur de doom9 posa la 0.5.0 sur un film 4K,
dans DaVinci Resolve, et Resolve se ferma. Une image y pèse vingt fois celle d'une cassette, et Rust
arrête net un programme à qui la mémoire manque.

Le greffon s'en garde maintenant de trois façons. D'abord, il ne garde que ce qui servira encore.
Chaque étape du calcul rend un résultat [à son dernier
usage](pipeline-qtgmc.md#ce-que-garde-chaque-étape), au lieu d'en tenir toujours le même nombre.

Ensuite, il règle son avance sur la machine. Toutes ses chaînes ensemble visent le quart de la
mémoire, la part que s'accorde aussi AviSynth+. Une cassette n'y perd rien ; en 4K, sur une machine
de 16 Go, il ne mène plus que quelques images de front.

Enfin, sous Windows, il regarde avant de prendre un bloc ce qui resterait ensuite, et laisse
toujours 256 Mo à son hôte. S'il n'y a pas assez, il oublie tout, mène moitié moins d'images de
front, et recommence celle qu'on attend ; puis moitié moins encore, jusqu'à n'en plus mener qu'une.
Il y perd du temps, mais pas un octet ne change. Au-delà, il renonce à l'image, dit pourquoi, et
l'hôte garde la main. Linux et macOS, eux, accordent volontiers une mémoire qu'ils n'ont pas : c'est
en écrivant dans un bloc qu'on découvre qu'il manquait. On s'y tient aux deux premières précautions.

Pour en juger, nous avons écrit un petit hôte, qui demande comme Resolve des images en nombres à
virgule, à la cadence de la source, une à la fois ou dix. Le voici sur une machine de GitHub, avec
quatre fils et 16 Go, le greffon calculant en 16 bits. La mémoire est celle de l'hôte et du greffon
ensemble :

| Le film | Demandes à la fois | la 0.5.0 | maintenant |
|---|---|---|---|
| 60 images de 1080i | 1 | 8,1 s et 2,6 Go | 7,2 s et 1,1 Go |
| | 10 | 9,4 s et 4,2 Go | 6,8 s et 1,7 Go |
| 30 images de 4K | 1 | 18,1 s et 9,7 Go | 13,5 s et 3,3 Go |
| | 10 | l'hôte tombe | 13,5 s et 5,6 Go |

Puis nous avons pris la mémoire de cette machine, jusqu'à n'en laisser que 700 Mo, et remis le
greffon au travail sur les mêmes films, en relevant à chaque milliseconde ce qui restait : 254 Mo au
plus bas, car les autres programmes bougent un peu, et toutes les images étaient justes.

### Plusieurs images à la fois

VapourSynth demande autant d'images que la machine a de fils, et elles arrivent dans le désordre.
Celle du fond attend encore sa source que d'autres, dix rangs plus loin, sont déjà finies. Si les
étapes ne regardaient que ces dernières, elles oublieraient ce qu'il faut à la première. Il faudrait
le refaire, donc refaire d'abord ce dont il vient, et de proche en proche tout ce qui précède. Le
greffon note donc chaque image, depuis sa demande jusqu'à sa fin, et les étapes gardent ce qui sert
de la première à la dernière.

Deux autres habitudes d'un hôte coûtaient cher. Un filtre placé après nous ne garde parfois qu'une
image sur deux, comme `SelectEven()` ; l'avance calculait aussi les autres, que personne ne voulait.
Elle suit maintenant son pas. Et un script peut montrer ensemble deux endroits du même clip : à
chaque demande, l'un faisait oublier l'autre. Ils ont maintenant chacun leur chaîne.

Voici ce qu'il en coûtait, et ce qu'il en coûte, pour 120 images du match de football de
[`verification.md`](verification.md) dans VapourSynth, avec `Slower` : d'abord sur les quatre fils
de notre portable, puis quand on lui en fait mener douze. Les images sont toujours les mêmes.

| | 4 fils, 0.5.0 | maintenant | 12 fils, 0.5.0 | maintenant |
|---|---|---|---|---|
| le film d'un bout à l'autre | 4,4 s | 4,4 s | 5,4 s | 4,8 s |
| une image rendue sur deux | 4,8 s | 4,8 s | 7,1 s | 4,7 s |
| à la cadence de la source (`FPSDivisor=2`) | 5,4 s | 4,6 s | 28,5 s | 4,7 s |
| deux endroits ensemble | 41,7 s | 6,5 s | 77,0 s | 5,7 s |

La mémoire, elle, est partout divisée par deux ou par trois.

## AviSynth+ et VapourSynth

QTGMC est né chez le premier, et le second l'a adopté. La traduction y est presque mot à mot.

    QTGMC_rs(Preset="Slower")                                   # AviSynth+
    clip = core.qtgmc.QTGMC(clip, Preset="Slower", TFF=True)    # VapourSynth

Les réglages ont les noms et le sens de ceux de havsfunc, qui sont presque tous ceux de -Vit-. Un
script écrit pour l'un ou pour l'autre n'a qu'un nom de fonction à changer. `EdiThreads` et
`DftThreads`, par quoi l'on disait à chaque greffon d'AviSynth combien de fils prendre, sont
acceptés et restent sans effet : le partage se fait tout seul, et `Prefetch` est inutile.

Le clip dit lui-même quelle trame vient en premier, et l'on suit ce qu'il dit, sauf si `TFF` dit le
contraire. Sous VapourSynth, c'est la propriété `_FieldBased` ; si elle manque, le greffon s'arrête
et demande. Sous AviSynth, un clip a toujours un ordre, même quand personne ne le lui a donné :
mieux vaut l'écrire (`AssumeTFF()`). Chaque image rendue garde les propriétés de celle dont elle
vient, à deux près : elle n'est plus entrelacée, et dure deux fois moins longtemps. Cette seconde
correction, havsfunc et QTGMC l'oublient ; elle ne compte que pour les vidéos à cadence variable. Le
son, enfin, traverse AviSynth sans qu'on y touche.

La porte d'AviSynth n'existe que sous Windows, et demande au moins AviSynth+ 3.7.1. Celle de
VapourSynth est ouverte partout.

## VirtualDub

Avery Lee publia VirtualDub en 2000, et bien des cassettes ont été capturées puis nettoyées avec
lui. [VirtualDub2](https://github.com/shekh/VirtualDub2), de shekh, en est la suite, et le même
fichier sert à l'un et à l'autre. Un filtre y trouve ce qu'il faut à QTGMC : VirtualDub lui donne
plusieurs images de la source à la fois, et le laisse changer la cadence. *Bob doubler*, un filtre
livré avec le programme, la double déjà.

On pose QTGMC dans la liste des filtres. Son dialogue a les réglages courants, et une ligne où
écrire les autres comme pour le programme. Un script le règle de même :

    VirtualDub.video.filters.BeginUpdate();
    VirtualDub.video.filters.Clear();
    VirtualDub.video.filters.Add("QTGMC");
    VirtualDub.video.filters.instance[0].Config("Preset=Slower TFF=True");
    VirtualDub.video.filters.EndUpdate();
    VirtualDub.video.SetRange();

`BeginUpdate`, `EndUpdate` et `SetRange` n'y sont pas pour l'ornement : sans eux, VirtualDub2 ne
voit pas que le film a doublé, et s'arrête au milieu. Le VirtualDub d'origine ne connaît pas les
deux premiers. À la place des trois, on lui dit la nouvelle longueur, 500 images pour un film qui en
avait 250 :

    VirtualDub.subset.Clear();
    VirtualDub.subset.AddRange(0, 500);

Dans la fenêtre du programme, il n'y a rien de tel à faire.

Avant chaque image, VirtualDub demande lesquelles de la source il y faudra, les apporte toutes
ensemble, et attend la nôtre. Pour que tous les cœurs travaillent, le greffon lui fait donc apporter
aussi celles des images suivantes. Mais VirtualDub n'en donne pas plus de trente-deux. Avec les
réglages ordinaires, il en faut sept pour une image, et l'avance se contente des autres. Avec des
réglages qui regardent plus loin, elle se raccourcit, et les images restent les mêmes.

Une vidéo de 10 bits arrive dans des nombres de 16, et ce n'est qu'à la première image qu'on sait
combien de bits comptent : VirtualDub2 l'écrit sur elle, par la valeur du blanc. Le greffon l'attend
donc pour monter sa chaîne. Nous avions prévu 1 023, le plus grand nombre de 10 bits. Or VirtualDub2
dit 1 020, quatre fois 255, quand la vidéo suit les niveaux de la télévision, et c'est presque
toujours le cas. Le greffon n'y reconnut rien, crut avoir affaire à 16 bits, et du premier film de
10 bits qu'on lui donna, pas une image n'était juste. Le VirtualDub que jouent nos essais se
trompait comme nous ; il dit maintenant ce que dit le vrai.

Le VirtualDub d'origine entre par une porte plus ancienne. Il ne donne à ses filtres que des images
de 8 bits : une capture de 10 bits y est réduite avant de nous arriver. Pour elle, mieux vaut
VirtualDub2.

Nous n'avions d'abord ouvert cette porte qu'à sa dernière version, la 1.10. Or un lecteur de
VideoHelp [travaille avec la 1.9.11][videohelp], et il ne s'en fallait que d'un zéro. Pour laisser
VirtualDub ranger à sa guise l'image que nous rendrons, on lui tend une distance nulle entre deux
lignes. La 1.10 la met à zéro d'elle-même avant de nous appeler. La 1.9.11 nous donne celle de la
source, mais elle comprend le zéro aussi bien : il suffisait de l'écrire.

[videohelp]: https://forum.videohelp.com/threads/421641-New-tool-qtgmc-QTGMC-as-a-single-program

Les deux portes n'existent que sous Windows.

## En 32 bits

Un programme ne charge que des greffons faits comme lui : un VirtualDub de 32 bits ne peut pas
ouvrir une bibliothèque de 64. Or il en reste, et souvent pour une bonne raison, un vieux codec, un
filtre que personne n'a refait en 64 bits. Le greffon existe donc aussi pour eux, dans l'archive
`windows-x86`, et un AviSynth+ de 32 bits le prend de même. Il lui faut Windows 10 ou 11, comme au
programme : la bibliothèque standard de Rust ne connaît plus les versions d'avant. Les images sont
celles du programme, à l'octet près. Ce qui change, c'est le temps et la mémoire : si vous avez le
choix, prenez les 64 bits.

Le temps, d'abord. Un processeur tient les nombres de son calcul dans des registres, quelques cases
à portée de main ; ce qui n'y entre pas se pose en mémoire et se reprend, avec un détour à chaque
fois. Dans un programme de 32 bits, une instruction n'a que trois chiffres binaires pour désigner un
registre, et n'en nomme donc que huit. Quand AMD fit passer cette famille de processeurs à 64 bits,
en 2003, il y ajouta un quatrième chiffre, et le même processeur en montre seize.

C'est dans NNEDI3 que cela se paie. Avec `Slower`, il fait plus de six mille produits pour chaque
pixel qu'il devine. Le processeur en commence deux séries de huit par cycle, mais ne rend chaque
résultat que quatre cycles plus tard ; pour ne jamais le faire attendre, il faut mener huit séries
de front. En 64 bits, nous en menons douze. En 32, six séries, un poids et un pixel remplissent déjà
les huit registres, et le calcul a dû s'écrire autrement. Voici ce qu'il en reste, dans AviSynth+
3.7.6, en images par seconde, sur le portable et le film en 4:2:0 de [plus bas](#la-vitesse) :

| | `Slower` | `Medium` | `Faster` |
|---|---|---|---|
| le greffon, en 64 bits | 47 | 82 | 140 |
| le greffon, en 32 bits | 39 | 65 | 117 |
| QTGMC 3.396s, en 64 bits | 26 | 49 | 81 |
| QTGMC 3.396s, en 32 bits | 24 | 46 | 76 |

Le greffon garde donc les quatre cinquièmes de sa vitesse. Ces mesures ont été faites à tour de
rôle, un jour où la machine allait moins vite que pour celles de plus bas : seuls comptent leurs
rapports.

La mémoire, ensuite. Des adresses de 32 bits ne désignent que 4 Go, et Windows en garde d'ordinaire
la moitié. VirtualDub, son codec, ses autres filtres et le nôtre se partagent les 2 Go qui restent.
Une cassette n'en demande que le vingtième avec `Slower`, et moins du dixième avec `Placebo`. Mais
une image de 1080i pèse cinq fois plus, et la place peut manquer.

C'est donc ici que les précautions de [plus haut](#la-mémoire-et-le-4k) servent le plus, celle des
256 Mo surtout ; ce sont alors des adresses qu'on laisse à l'hôte. Dans un AviSynth+ tenu dans 2 Go,
le 1080i passe ainsi avec tous les préréglages, `Placebo` compris, sur 8 bits et sur 10 bits en
4:2:0. En 4:2:2 au-delà de 8 bits, il passe jusqu'à `Very Slow` ; `Placebo` y demande trop, de même
que `SourceMatch=3` avec `Lossless=2`. Près de la limite, le temps s'en ressent : ce `Very Slow`
prend de 20 à 60 % de temps en plus qu'en 64 bits, selon le nombre de fils.

Au-delà, le greffon renonce à l'image et dit pourquoi, et l'hôte garde la main. Qu'on lui rende de
la place, et il reprend où il en était, avec les bonnes images. Pour l'éprouver, nous avons réservé
dans VirtualDub2 des adresses sans rien y mettre, de plus en plus : sur une cassette, il a fallu en
prendre 1,5 Go pour qu'il refuse.

## Les logiciels de montage

Pendant longtemps, chaque logiciel eut sa propre façon d'accueillir des effets, et leurs auteurs
devaient tout réécrire pour chacun. Au début des années 2000, Bruno Nicoletti, de The Foundry, mena
l'effort d'où sortit une norme commune, **OpenFX**, que DaVinci Resolve, Nuke, VEGAS Pro, Fusion et
Natron suivent aujourd'hui. C'est la dernière porte, et la plus délicate, car un désentrelaceur
demande deux choses qu'un effet n'a guère l'habitude de demander : changer la cadence, et regarder
les images voisines.

### Le temps

QTGMC rend d'ordinaire deux images pour une ; or, dans un montage, un effet n'a pas le droit de
changer la cadence. L'hôte demande une image par instant du montage, et n'en veut pas d'autres.

Mais posez une vidéo de 25 images par seconde dans un montage qui en a 50. Le logiciel montre
chacune deux fois de suite, et appelle l'effet à chaque fois. Cela suffit : au premier appel, on
rend l'image de la première trame, au second celle de la seconde.

```text
le montage à 50   |  0  |  1  |  2  |  3  |  4  |  5  |
la source         |  image 0  |  image 1  |  image 2  |
ce qu'on rend     |  0a |  0b |  1a |  1b |  2a |  2b |
```

Voilà pourquoi le montage doit aller au double de la vidéo. S'il va à la même cadence, il n'y a
qu'un appel par image, et l'une des deux trames est perdue pour le mouvement, comme avec
`FPSDivisor=2`.

Il y a un piège. Si l'on a coupé le clip au milieu d'une image, le premier instant en montre la
seconde moitié, et tout est décalé d'un cran. Le greffon regarde donc où l'image de la source
change : c'est là qu'une paire commence. Et une vidéo qui a vraiment cinquante images différentes
par seconde se reconnaît au même signe.

Il y en a un second, où nous sommes tombés. Pour suivre le mouvement, QTGMC regarde les images
d'avant et celles d'après, et c'est par un instant qu'on les nomme à l'hôte. BananaV compte comme le
montage : à l'instant 4, qui montre l'image 2, il faut lui demander le 6 pour avoir la 3. DaVinci
Resolve compte en images de la source : le 5 lui suffit pour donner la 3, et au 6 il donne la 4. Le
greffon croyait donc voir l'image changer à chaque instant ; il prenait la vidéo pour une vraie de
cinquante images par seconde, et ne rendait qu'une trame sur les deux. Mais Resolve dit aussi, à
chaque instant, le rang de l'image qu'il montre. Quand un hôte est si obligeant, on l'écoute au lieu
de deviner.

Natron fait exception. Il laisse un effet doubler la cadence : avec *One per field*, dans le menu
*Images*, le greffon s'en charge lui-même.

### Les couleurs

Une vidéo range ses images en une luma, la clarté, et deux chromas, la couleur, sur huit bits
d'ordinaire. Un logiciel de montage les change en rouge, vert et bleu, avec des nombres à virgule.
QTGMC ne connaît que les premières. Le greffon refait donc à l'envers le calcul de l'hôte, et
retombe sur les nombres du fichier, tous : un essai le vérifie pour chacun d'eux. Il faut seulement
savoir comment la vidéo était codée, ce que l'hôte ne dit pas. Le menu *Colour matrix* prend Rec.
601 jusqu'à 576 lignes, Rec. 709 au-delà, et l'on peut en décider autrement.

La vidéo n'avait aussi qu'un point de chroma pour deux de luma, ou moins. L'hôte a inventé les
autres. On les laisse, et l'on n'emploie que ceux du fichier : il y a un tiers de points en moins à
calculer.

Reste la **lumière linéaire**. Les nombres d'une vidéo ne comptent pas la lumière, mais ce qu'en
voit l'œil, qui distingue bien mieux deux gris sombres que deux gris clairs. Un logiciel de trucage,
lui, préfère compter la lumière, pour que deux lampes en vaillent deux. Rangés tels quels sur huit
bits, ses gris sombres se confondraient. Chez Natron et chez Nuke, qui comptent ainsi d'ordinaire,
le greffon repasse donc par la courbe de la vidéo. Ailleurs, le menu *Light* permet de le demander,
si le projet est réglé en lumière linéaire.

Dans les nombres à virgule de l'hôte, on ne voit plus si le fichier avait huit bits ou davantage. Le
greffon suppose qu'il en avait huit, comme presque toutes les vidéos entrelacées. Pour une capture
de dix bits, cochez *16 bits* : sans quoi ses clartés se confondraient quatre par quatre. Pour une
cassette, la case ne ferait qu'allonger le calcul.

### Ce qui change en amont

On retouche l'étalonnage du clip, placé avant l'effet, et l'hôte ne nous en prévient pas. Nous
gardons pourtant en mémoire ce que nous avons calculé des images d'avant. Le greffon compare donc
chaque image qu'on lui montre à ce qu'il en avait vu, et repart de zéro si elle a changé.

Cette prudence nous a joué un tour. Dans BananaV, l'image du moment et celle qu'on demande d'avance
ne suivent pas le même chemin, et un point sur cent mille y est arrondi autrement. Le greffon
croyait à chaque image que tout avait changé, et recommençait. Un niveau de plus ou de moins ne
compte plus.

DaVinci Resolve nous en a joué un autre. Avant un export, il fait un aperçu : une douzaine d'images,
qu'il fait rendre à rebours. Si l'on en demande une au-delà, il redonne la dernière qu'il a, sans le
dire. Le greffon crut donc que neuf images de suite n'en faisaient qu'une, et calcula d'avance sur
cette foi. À l'export, Resolve donnait les bonnes. Le greffon vit bien qu'elles avaient changé, mais
il reprit la même chaîne, avec tout ce qu'elle avait calculé de faux, et le film resta figé un tiers
de seconde. Désormais une chaîne prise en défaut ne sert plus. Et quand une image est en tout point
celle d'à côté, on la redemande, jusqu'à ce que l'hôte la montre lui-même.

### Les copies

Un logiciel fait volontiers plusieurs copies d'un même effet, une par fil. Quand BananaV écrit un
fichier, il en a deux, et l'une reçoit les images paires, l'autre les impaires. Chacune ayant sa
chaîne, presque tout était calculé deux fois. Les chaînes appartiennent maintenant au greffon, et
les copies qui regardent le même endroit du même film s'en partagent une. On rend celles qui n'ont
pas servi depuis dix secondes : un montage compte parfois cent clips, quand une chaîne tient
quelques centaines de mégaoctets, et cinq fois plus en 1080i.

Baselight va plus loin. Il fait une copie pour chaque image, et la jette dès qu'elle l'a rendue. La
chaîne partait avec elle, et tout recommençait à l'image suivante. Le résultat était juste, mais un
lecteur de doom9 n'en tirait que [sept images par seconde][baselight] sur un Mac M2, quand notre
petit portable en fait cinquante ailleurs. Une copie qui s'en va laisse donc maintenant sa chaîne à
la suivante, et ce qu'elle savait du clip. Dans le logiciel de montage que jouent nos essais, réglé
pour en user comme Baselight, on passe ainsi de 4 à 50 images par seconde, sur un film de 720 pixels
sur 480. Et comme personne ne nous dit que l'export est fini, un veilleur rend la mémoire dix
secondes après la dernière image.

[baselight]: https://forum.doom9.org/showthread.php?p=2053928#post2053928

### Qui attend qui

Pour que deux fils n'écrivent pas ensemble au même endroit, on y met un verrou : le second attend
que le premier ait fini. Or DaVinci Resolve prépare ses images dans un fil, et les rend dans un
autre. Au premier essai, celui qui rendait nous demandait une image ; le greffon fermait son verrou,
et demandait à Resolve la voisine dont il avait besoin. Celui qui préparait devait la fournir, mais
il voulait d'abord nous interroger sur la suite, et trouvait le verrou fermé. Chacun attendait
l'autre. L'export restait à sa première image, et la machine ne faisait rien. Edsger Dijkstra
appelait cela [l'étreinte mortelle][ewd123], dans un texte publié en 1968 où il montrait déjà
comment s'en garder.

Pour nous, une règle suffit : ne garder aucun verrou pendant qu'on demande quelque chose à l'hôte.
Nos essais n'avaient rien vu, parce que le logiciel de montage qu'ils jouent ne faisait qu'une chose
à la fois. Il en fait maintenant deux.

[ewd123]: https://www.cs.utexas.edu/~EWD/transcriptions/EWD01xx/EWD123.html

### Dans quels logiciels

| Logiciel | |
|---|---|
| DaVinci Resolve 20.3.2, version gratuite, sous Windows | essayé |
| Natron 2.5.0 | essayé |
| BananaV 0.4.0 | essayé |
| Baselight, sous macOS | [un lecteur de doom9][baselight] s'en sert ; nous ne l'avons pas nous-mêmes |
| VEGAS Pro, Nuke, Fusion | pas encore essayés ; d'après leur description, ils donnent ce qu'il faut |
| Kdenlive, Shotcut | impossible : leur moteur commun, MLT, ne donne à un effet que l'image du moment |

Si vous vous servez de l'un des autres, [dites-nous](https://github.com/nico579/qtgmc-rs/issues) ce
qu'il en est.

Deux précautions valent partout. L'effet doit venir en premier, avant tout ce qui agrandit ou
déplace l'image : une fois l'image étirée, ses lignes ne sont plus celles des trames, et rien ne les
retrouvera. Pour la même raison, le montage doit avoir la taille de la vidéo quand le logiciel met
le clip à cette taille avant d'appliquer les effets, comme le font DaVinci Resolve et Baselight. Et
le logiciel ne doit pas désentrelacer de son côté.

Or DaVinci Resolve et VEGAS Pro le font d'office. Le premier, depuis sa version 17, [désentrelace de
lui-même][resolve17] tout clip entrelacé qu'on pose dans un montage progressif. On l'en empêche en
déclarant le clip progressif (*Clip Attributes*, *Video*, *Field Dominance: Progressive*) : l'effet
reçoit alors les deux trames, mais plus rien ne lui dit laquelle vient la première. Il prend celle
du haut ; pour une cassette DV, choisissez l'autre (*Field order: Bottom field first*). VEGAS Pro,
lui, mêle les deux trames (*Deinterlace method: Blend Fields*) : il faut choisir *None*, et
désactiver le rééchantillonnage (*Resample mode: Disable*).

[resolve17]: https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_17_New_Features_Guide.pdf

## La vitesse

Voici combien d'images chacun rend par seconde, sur le petit portable de nos autres mesures (Intel
i3-8130U, deux cœurs), à partir du match de football public de
[`verification.md`](verification.md#la-vitesse), de 704 pixels sur 576, en 4:2:2. Chaque commande
est chronométrée tout entière, trois fois, sur 300 images qui en donnent 600 ; on garde la médiane.

| | `Slower` | `Medium` | `Faster` |
|---|---|---|---|
| le programme | 48 | 88 | 170 |
| VapourSynth, le greffon | 43 | 86 | 152 |
| VapourSynth, havsfunc r33 | 21 | 55 | 87 |
| AviSynth+, le greffon | 48 | 90 | 161 |
| AviSynth+, QTGMC 3.396s | 25 | 51 | 75 |
| OpenFX, le greffon | 42 | 84 | 131 |

Le même film en 4:2:0 :

| | `Slower` | `Medium` | `Faster` |
|---|---|---|---|
| le programme | 58 | 98 | 186 |
| VapourSynth, le greffon | 56 | 98 | 174 |
| VapourSynth, havsfunc r33 | 31 | 64 | 110 |
| AviSynth+, le greffon | 56 | 103 | 184 |
| AviSynth+, QTGMC 3.396s | 31 | 60 | 98 |

Dans AviSynth+ et dans VapourSynth, le greffon va donc comme le programme, à quelques images près.
En OpenFX, il perd un peu de temps à changer les couleurs dans un sens, puis dans l'autre ; cela se
voit surtout quand QTGMC va vite. L'hôte de cette mesure est le plus simple qui soit, écrit pour
elle : il garde le film en mémoire et n'affiche rien. Les vrais ajoutent leur propre travail, qui
domine : pour écrire un fichier, BananaV et Natron prennent déjà de 75 à 90 millisecondes par image
quand ils n'ont rien à désentrelacer. QTGMC y ajoute de 8 à 32 millisecondes avec `Slower`, et une
dizaine au plus avec `Faster`.

VirtualDub2 est venu plus tard, et l'on n'a comparé que le programme et lui, à tour de rôle, sur le
film en 4:2:0. Avec `Slower`, ils rendent l'un comme l'autre 53 images par seconde ; avec `Faster`,
le programme en rend 140, et VirtualDub 129. Cet écart est d'un tiers de seconde sur tout le film.
Or il en faut deux fois plus à VirtualDub, sans aucun filtre, pour s'ouvrir, lire le film et se
fermer : le greffon lui-même n'y ajoute rien.

En 1080i, avec `Faster`, le programme rend 31 images par seconde, le greffon 28 dans AviSynth+ comme
dans VapourSynth, et 25 en OpenFX.

Les greffons de VapourSynth étaient ceux de décembre 2026 (R82, MVTools 29), et AviSynth+ avait les
réglages qui lui vont le mieux sur cette machine, `Prefetch(6)` et `EdiThreads=1`.

## Comment on sait que les images sont justes

**Dans VapourSynth**, havsfunc et le greffon tournent dans le même script, et l'on compare leurs
images octet par octet : les préréglages, le débruitage, `SourceMatch`, `ShutterBlur`, les quatre
formats de chroma, les images demandées à l'envers, au hasard ou par vingt filtres à la fois. Aucune
ne diffère. [`tools/check_plugin.py`](../tools/check_plugin.py) refait ensuite, sur les cinq sortes
de machines pour lesquelles nous publions, les cinquante cas dont `cargo test` connaît les
empreintes, sur ses quatre films de 8, 10 et 16 bits.

**Dans AviSynth+**, versions 3.7.3 et 3.7.6, on compare aux images du programme, avec et sans
`Prefetch`, dans l'ordre et dans le désordre, sur 8, 10 et 16 bits. Aucune ne diffère. La 3.7.6 de
32 bits donne le même résultat, en 4:2:0, en 4:2:2 et en 4:4:4. Avec `--avisynth`, le même outil y
refait les cinquante cas, en 64 et en 32 bits.

**Dans VirtualDub2** (la version 44282), on exporte le film par un script, et l'on compare encore :
YUY2, 4:2:0, 4:2:2, HuffYUV, 10 bits en `v210` et en FFV1, 16 bits en FFV1, et du RGB, que
VirtualDub change lui-même en 4:4:4 avant de nous le donner. On a pris les deux ordres de trames, et
plusieurs jeux de réglages, jusqu'à ceux qui regardent le plus loin. On a rogné l'image, exporté un
morceau du film, mis deux QTGMC à la file, et fait passer les filtres sur plusieurs fils, ce que les
préférences de VirtualDub permettent. Pas un pixel ne diffère. Le VirtualDub d'origine, dans sa
version 1.10.4, a passé les mêmes essais sur 8 bits, avec le même résultat. VirtualDub2 les a
repassés en 32 bits, sur 8 et 10 bits, en RGB, sur l'image rognée et avec deux QTGMC à la file.

La 1.9.11 ne sait ranger ses réglages que dans le registre de Windows. Pour ne pas toucher à ceux
de quelqu'un, on l'a essayée sur une machine de GitHub, que l'on jette ensuite, en 32 et en 64 bits,
sur des films en 4:2:2 et en 4:2:0, débruités, rognés, ou d'une taille qui ne tombe pas rond. Là non
plus, pas un pixel ne diffère. De l'original, il ne reste à essayer que la 1.10.4 de 32 bits.

**En OpenFX**, l'hôte a sa part. Dans Natron, les 48 images d'un essai en 4:2:2 sont celles du
programme, à l'octet près. Avec la case *16 bits*, un film de 10 bits en revient de même ; si le
projet compte en lumière linéaire, un point sur douze s'écarte, de deux niveaux sur 65 535 au plus.
BananaV, lui, passe par des couleurs sur huit bits. Sans nous, il est déjà à 55 décibels de sa
source ; avec nous, il est à 49,5 décibels des images du programme en `Slower`, à 54,5 en `Faster`,
ce que l'œil ne voit pas. DaVinci Resolve compte en nombres à virgule, mais il éclaircit l'image de
trois millièmes avant de nous la donner : un film de 8 bits exporté de là est à 51 décibels de celui
du programme.

On a refait l'essai dans Resolve sur un film de 10 bits, non compressé (`v210`). Avec la case *16
bits*, l'export emploie tous les niveaux d'une vidéo de 10 bits ; sans elle, un sur quatre à peu
près. Il reste pourtant à 52 décibels des images du programme : en lisant notre fichier, cette
version de Resolve lui avait ôté ses deux derniers bits. Donnons au programme le film ainsi réduit,
et l'on remonte à 59.

Les essais de `cargo test -p qtgmc-plugin` jouent eux-mêmes le logiciel de montage : ils coupent un
clip au milieu d'une image, changent la source en cours de route, demandent un réglage impossible,
font deux copies de l'effet, ou une par image, comptent les voisines à la façon de Resolve, en
donnent de fausses dans un aperçu, et rendent une image pendant que l'autre attend. Ils jouent aussi
VirtualDub, lui font proposer tous ses formats, et poussent les boutons du dialogue sans le montrer.

## Ce qu'il ne fait pas

- **Les nombres à virgule**, dans AviSynth+ et VapourSynth. Il y prend les clips de 8 à 16 bits, et
  pour les autres, le message dit quoi faire. Un logiciel de montage ne donne guère que des nombres
  à virgule : le greffon les range sur huit bits, ou sur seize si l'on a coché *16 bits*.
- **`EdiExt`**, qui désigne un fichier pour le programme et un clip chez havsfunc.
- **Changer la cadence** ailleurs que dans AviSynth+, VapourSynth, VirtualDub et Natron. Dans un
  logiciel de montage, `FPSDivisor` est donc refusé : c'est le menu *Images* qui décide.

## Le compiler

    cargo build --release -p qtgmc-plugin

La bibliothèque est dans `target/release`, sous le nom de `qtgmc_plugin`. Pour AviSynth+,
VapourSynth et VirtualDub, il suffit de la renommer. Celle de 32 bits se fait sous Windows, avec le
compilateur de Microsoft :

    rustup target add i686-pc-windows-msvc
    cargo build --release -p qtgmc-plugin --target i686-pc-windows-msvc

Pour les logiciels de montage, la norme veut un dossier qui dise à quel système la bibliothèque est
destinée :

```text
QTGMC.ofx.bundle/Contents/Win64/QTGMC.ofx
QTGMC.ofx.bundle/Contents/Linux-x86-64/QTGMC.ofx
QTGMC.ofx.bundle/Contents/Linux-aarch64/QTGMC.ofx
QTGMC.ofx.bundle/Contents/MacOS/QTGMC.ofx          et QTGMC.ofx.bundle/Contents/Info.plist
```

Sur Mac, un seul fichier sert aux deux sortes de puces : on compile pour chacune, et `lipo` réunit
les deux.
