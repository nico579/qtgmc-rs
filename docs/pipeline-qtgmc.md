# QTGMC (preset Slower) : ce que calcule le pipeline, et comment le calculer plus directement

Ce document décrit ce que fait réellement `QTGMC(Preset='Slower')`, lu dans le code de
havsfunc r33, de MVTools v24 et de znedi3 r3.3, puis en tire un procédé équivalent plus
direct. Les paramètres sont ceux du preset Slower : les autres presets changent des
valeurs, pas la structure.

C'est un carnet de laboratoire, qui suppose connu le [guide](comprendre.md). Sauf mention
contraire, ses mesures sont prises sur une même capture de cassette VHS, en SECAM, numérisée
en MJPEG 4:2:2 et recadrée à 688x560, et sur un ordinateur portable à deux cœurs et quatre
fils, un Core i3-8130U de 2018. La capture est privée ; les commandes sont données pour
refaire les mesures sur une autre.

## Le problème, et l'idée de Didée

Prenons une ligne horizontale fine et immobile, haute d'un pixel. Elle n'appartient qu'à
l'une des deux trames. Quand on « bobbe », c'est-à-dire qu'on fait de chaque trame une
image pleine hauteur en devinant les lignes manquantes, cette ligne est vue sur une image
sur deux et devinée sur l'autre : elle scintille. Aucun interpolateur spatial, NNEDI3
compris, ne retrouve une information que la trame ne contient pas. Il la devine, et ses
erreurs alternent d'une image à l'autre.

Didée traite ce scintillement comme un bruit temporel. Le contenu de l'image n se
retrouve, déplacé par le mouvement, dans les images n±1 (l'autre parité) et n±2 (la
même). Si l'on compense le mouvement puis qu'on moyenne avec le noyau binomial
(1,4,6,4,1)/16, chaque parité reçoit le même poids total (1+6+1 = 4+4) et les erreurs
alternées s'annulent. Tout le reste du pipeline sert à deux choses : estimer ce mouvement
malgré le scintillement, et rendre la netteté que la moyenne a retirée sans créer de halos.

## Le pipeline, opération par opération

Notations : B3 est le flou 3x3 (1,2,1)⊗(1,2,1)/16, Gσ un flou gaussien d'écart type σ,
vmin et vmax le minimum et le maximum sur trois pixels verticaux, C±k(x) l'image x de
l'instant n±k compensée en mouvement vers n. Sauf mention contraire, une opération porte
sur Y, U et V.

1. **Bob.** Chaque trame est agrandie verticalement par Catmull-Rom (fmtconv, bicubic
   b=0, c=0,5) : les lignes présentes sont recopiées, les manquantes valent (-1,9,9,-1)/16
   de leurs voisines verticales. Ce bob ne sert qu'à la recherche de mouvement.

2. **Clip de recherche.**
   - bin0 : moyenne binomiale (1,4,6,4,1)/16 de bob(n-2..n+2), sans compensation de
     mouvement. Le code l'obtient par deux moyennes plates (AverageFrames sur 3 et 5
     images) et deux Merge (0,357 puis 0,125). Le QTGMC d'AviSynth l'arrêtait aux
     changements de scène ; havsfunc r33 le demande encore, mais n'y parvient plus (voir
     « La coupe que havsfunc a perdue »).
   - rep0 = KOBSF(bin0, bob, 4) : de la correction temporelle bin0 - bob, on ne garde que
     les parties fines verticalement (le scintillement corrigé). Là où la différence est
     large, c'est du flou de mouvement, et l'on revient au bob (détail au point 8).
   - spatial = 0,9·G1,9(B3(rep0)) + 0,1·rep0. Le gaussien est obtenu en « redimensionnant »
     l'image à w+ε avec fmtconv (noyau gauss, p=2, soit σ ≈ 1,9 pixel). Ce flou ne vise pas
     le bruit, que la moyenne a déjà réduit : il rabaisse les contours, dont la SAD passerait
     sinon les seuils de MDegrain là même où l'image scintille (Didée, sur doom9, le
     3 novembre 2010).
   - tweak = bob borné à rep0 ± 3 ; srch = spatial ± 2 si tweak s'en écarte de plus de 7,
     sinon (51·spatial + 49·tweak)/100.
   - DitherLumaRebuild(s0=1) : Y' = 256·(Y-16)/219 borné à [0, 255], U et V étirés de
     128/112 autour de 128. C'est un ajout de havsfunc : le script de -Vit- n'étirait rien
     (voir `docs/ecarts.md`, « L'étirement des clartés »).

3. **Mouvement.** MSuper construit une pyramide de 6 niveaux (réduction 2x par le filtre
   (1,3,3,1)/8) et, au niveau fin, trois plans demi-pixel interpolés par le filtre de
   Wiener (1,-5,20,20,-5,1)/32. MAnalyse tourne quatre fois par image : vers n+1, n-1,
   n+2 et n-2. Les blocs font 16x16 et se recouvrent de 8 (89x71 blocs en 720x576). Du
   niveau le plus grossier au plus fin, chaque bloc part de prédicteurs : vecteur nul,
   mouvement global, vecteur du niveau grossier interpolé, médiane et voisins gauche,
   haut et diagonal. Il cherche ensuite exhaustivement dans un rayon de 2 aux niveaux
   grossiers, par hexagone puis carré au niveau fin, jusqu'au demi-pixel. Le coût d'un
   candidat est SAD(Y+U+V) + λ·|v - prédicteur|²/256, avec λ = 400 atténué par le
   facteur (LSAD/(LSAD + SADpréd/2))², plus une pénalité de 25/256 du SAD pour un vecteur
   qui n'est pas un prédicteur. Les blocs sont parcourus en serpentin, si bien que
   chaque ligne profite de ses voisins déjà estimés.

4. **Interpolation fine.** edi = NNEDI3 (znedi3) sur chaque trame, pour Y, U et V. Pour
   chaque pixel manquant, un petit réseau de pré-tri (4 neurones sur 4x16 pixels, traité
   par groupes de quatre pixels) décide si le cubique (-3,19,19,-3)/32 suffit. Sinon le
   prédicteur (32 neurones, fenêtre 16x6 : trois lignes de la trame au-dessus, trois en
   dessous) calcule, sur la fenêtre normalisée par sa moyenne μ et son écart type σ,
   32 poids softmax et 32 valeurs elliott x/(1+|x|) ; le pixel vaut
   μ + 5σ·Σ softmax·elliott / Σ softmax.

5. **Lissage temporel TR1, le cœur.** deg1 = MDegrain1(edi, vecteurs ±1) et
   deg2 = MDegrain1(edi, vecteurs ±2), seuil thSAD = 640 ; puis
   bin1 = 0,9375·(0,8·deg1 + 0,2·deg2) + 0,0625·edi. Quand les blocs correspondent bien,
   cela redonne la binomiale (1,4,6,4,1)/16, compensée cette fois. Chaque voisin compte
   d'autant moins que le SAD de son bloc est fort : w = (th²-SAD²)/(th²+SAD²), th étant
   ramené à la taille du bloc et à la chroma (640 devient 5120). Les blocs se recouvrent
   et se fondent par fenêtres cos² (OBMC). Une image où plus de 98/256 des blocs dépassent
   un SAD de 1440 est un changement de scène et n'apporte rien.

6. **Netteté (SMode=2).** v = (vmax(bin1) + vmin(bin1))/2, puis
   res = bin1 + 1,5·(bin1 - B3(v)). Le facteur vient de
   Sharpness·2·(0,2 + 0,15·TR1 + 0,25·TR2) = 1,5.

7. **Limitation.** Back blend (Sbb=1, luma seule) : bb = res - G1,2(B3(res - bin1)), qui
   retire la part basse fréquence de l'accentuation (fmtconv gauss p=5, σ ≈ 1,2). Puis
   lim = bb borné entre le minimum et le maximum de {edi, C-1(edi), C+1(edi)}
   (SLMode=2, SLRad=1), les deux compensations venant de MCompensate avec les vecteurs ±1.
   L'accentuation ne peut donc pas sortir de ce que montrent l'image et ses deux voisines.

8. **Lissage final TR2 et Rep2.** stable = MDegrain1(lim, vecteurs ±1, thSAD = 256), qui
   exige un nouveau MSuper de lim. Puis sortie = KOBSF(stable, edi, 4) : avec d = edi - stable,
   les parties positives de d qui survivent à une ouverture verticale (vmin, vmin,
   deflate, vmax, vmax) sont rendues, de même pour les parties négatives avec la
   fermeture duale (vmax, vmax, inflate, vmin, vmin). Le lissage n'est conservé que là où
   il corrige un détail fin, haut d'une ou deux lignes.

## Ce que fait la moyenne binomiale

Une mire immobile le montre (688x560, fond à 50, traits à 200, désentrelacée par
le port, identique à havsfunc). On y lit le contraste rendu, sur deux images
consécutives ; tisser les deux trames rendrait partout 100 %. `tools/mire.py` la
dessine, puis mesure la vidéo désentrelacée.

| | ligne d'un pixel | rayures d'un pixel | rayures de deux pixels |
|---|---|---|---|
| bob NNEDI3 seul | 100 % puis 0 % | 0 % (blanc uni puis noir uni) | 100 % |
| Slower | 75 % | 0 % | 100 % |
| Fast | 63 % | 0 % | 87 % |
| Slower, Lossless=2 | 94 à 97 % | 0 % | 100 % |
| Slower, SourceMatch=3 Lossless=2 | 88 à 97 % | 0 % | 116 % |

La ligne d'un pixel n'appartient qu'à une trame. Le bob la montre une image sur
deux : elle scintille. Les noyaux binomiaux donnent à chaque parité le même poids
total, propriété du triangle de Pascal dont la somme alternée est nulle, (1 - 1)^n
= 0 : à chaque instant, la ligne vue et la ligne devinée comptent chacune pour
moitié. La ligne ne scintille plus, mais à mi-contraste : 50 % exactement à la
sortie de la binomiale (étage `binomial1` du port), à chaque image. Le
renforcement la porte ensuite à 79 %, le bornage la ramène à 75 %. L'erreur de
l'interpolateur n'est pas supprimée, elle est rendue constante : le scintillement
devient mollesse.

Les rayures d'un pixel vont plus loin. Chaque trame les voit uniformes, l'une
blanche, l'autre noire, et la moyenne en fait un gris uni. Lossless, qui remet les
lignes d'origine, ne les sauve pas : vues de près, des rayures immobiles d'un
pixel ressemblent trait pour trait au peigne que laisse un objet en mouvement, et
QTGMC lisse le peigne. Sans savoir si le pixel bouge, il ne peut distinguer le
détail du défaut. SourceMatch, de son côté, dépasse la source sur les rayures de
deux pixels (116 %) : sa correction ajoute du contraste qui n'y était pas.

### Pourquoi Didée a procédé ainsi

Il l'a dit lui-même le 8 juin 2008, sur
[doom9](https://forum.doom9.org/archive/index.php/t-133826.html), à quelqu'un qui lui
proposait de garder les lignes transmises et de ne refaire que les autres d'après les
images voisines. C'est ce que faisaient déjà MVBob et MCBob, répondait-il, et cela
oblige à une grande prudence : vérifier que chaque compensation est bonne, et même
qu'elle apporte bien une ligne transmise, non une autre ligne devinée. Et quand l'objet
monte ou descend d'un nombre impair de lignes, il n'y a rien à apporter du tout.
TempGaussMC se permet au contraire de toucher aux lignes transmises, et c'est, disait-il,
ce qui fait sa force : il peut s'épargner presque toutes ces vérifications. Donner à
chaque parité le même poids éteint le scintillement à coup sûr, et le renforcement borné
rend ensuite une partie de ce que la moyenne a retiré. -Vit- y a ajouté SourceMatch et
Lossless, deux façons de revenir vers les lignes transmises une fois le mélange fait.
SourceMatch est une rétroprojection au sens d'Irani et Peleg (1991) : on réentrelace le
résultat, on mesure son écart aux trames, on corrige.

## Où passe le temps

Mesuré dans havsfunc, en coupant la chaîne après chaque étage, sur 200 images de la capture,
donc 400 images en sortie. Chaque ligne inclut les étages qui la précèdent :

- décodage MJPEG : 1,1 s ;
- bob : 1,5 s ;
- clip de recherche complet : 5,4 s ;
- MSuper : 5,4 s ;
- les quatre MAnalyse : 59,6 s ;
- NNEDI3 seul : 7,1 s ;
- QTGMC complet : 72,3 s, soit 5,5 images/s.

La recherche de mouvement prend donc à elle seule environ 54 secondes sur 72, les trois
quarts du temps. NNEDI3, qu'on croit souvent coûteux, n'en prend qu'un dixième, et tout
le reste (les deux lissages temporels, les compensations, la netteté, les deux KOBSF, les
autres MSuper) se partage le dixième restant. Fusionner ces étages simplifie le code mais
ne peut gagner qu'une petite part du temps : l'essentiel se joue dans l'estimation du
mouvement.

Le port renverse en partie ce tableau. Son estimation du mouvement va plus vite que celle
de MVTools : avant même l'optimisation décrite plus bas, sur 50 images de la capture, 100
en sortie, l'étage des vecteurs prenait 3,9 s contre 5,7 s. C'est elle qui lui donne
l'avantage en Slower, où ChromaMotion ajoute la chrominance aux SAD. Sur les préréglages
plus rapides, l'analyse ne porte que sur la luminance et pèse moins des deux côtés ; le
reste prend alors le dessus. Mesuré nœud par nœud en Medium, sur ces images, en temps CPU
cumulé des quatre fils : NNEDI3 27 %, MAnalyse 20 %, MDegrain 15 %, MCompensate et KOBSF 8
% chacun, le flou gaussien 4 %, MSuper 2,5 %, les attentes entre fils 1,5 %, et les petits
étages (moyennes temporelles, clip de recherche, réaffûtage, bornage, bob, lecture de la
source) 14 %. Ces petits étages pesaient près d'un cinquième avant d'être fusionnés :
VapourSynth les exécute avec des noyaux vectoriels dédiés, et le port s'en remettait à la
vectorisation automatique en SSE2, qui réussissait pour certains (MakeDiff) et beaucoup
moins pour d'autres (Merge, à volume de données égal, trois fois plus lent que MakeDiff) ;
ils ont depuis leurs propres noyaux (« Les petits étages, au pas de VapourSynth »). NNEDI3,
longtemps plus lent que znedi3, le devance maintenant de 10 % ; la section « Optimiser sans
changer un octet » raconte comment.

La taille des blocs déplace encore l'équilibre, et elle a révélé un piège propre à
Windows. MVTools choisit sa fonction de SAD une fois pour toutes, à la création du
filtre, parmi des versions écrites pour chaque taille de bloc. Le port faisait ce choix
à chaque appel, et le compilateur recopiait toute la fonction générique dans la
vérification d'un vecteur candidat. Or, sous Windows, les registres XMM6 à XMM15
appartiennent à l'appelant : une fonction qui s'en sert doit les sauvegarder en entrant
et les restaurer en sortant. Cette vérification, appelée des millions de fois,
sauvegardait donc dix registres et réservait 776 octets de pile pour une SAD de quelques
dizaines de cycles. Le port retient maintenant la fonction à la création, comme MVTools,
et garde hors ligne le cas générique, qui ne sert qu'aux tailles rares. Sur 20 images
très détaillées (40 en sortie), en blocs de 4 recouverts de 2, il passe de 33 s à 14,4 s,
contre 9,0 à 9,3 s pour havsfunc ; en blocs de 8 recouverts de 4, de 11 à 12 s à 5,1 à
5,6 s, contre 3,6 à 3,8 s ; en blocs de 64, de 6,6 s à 2,1 s. Aux blocs de 16 recouverts
de 8, il met 2,25 s contre 2,65 à 2,8 s, et son MAnalyse consomme 3,2 s de CPU contre
7,5 s pour celui de MVTools. Les petits blocs restaient alors plus lents qu'avec
MVTools, d'un facteur 1,5 environ. Mesurés de nouveau après l'optimisation décrite plus
bas, en temps total, démarrage compris des deux côtés, le port met 9,7 s contre 10,1 s
en blocs de 4, 3,3 s contre 3,6 s en blocs de 8, 1,7 s contre 3,4 s en blocs de 16 et
1,27 s contre 1,65 s en blocs de 64 : il passe devant à toutes les tailles. En blocs de 4,
en temps de calcul cumulé, son MAnalyse prend un peu moins que celui de MVTools (28 s
contre 29), mais MDegrain (5,5 s contre 4,2 s) et MCompensate (1,5 s contre 1,1 s) restent
plus lents. Leurs blocs de chroma, larges de deux pixels en 4:2:2, passent encore par le
chemin générique, sans noyau vectoriel : c'est la piste pour ces petits blocs.

## Ce que les briques ont imposé

Didée a publié TempGaussMC le 16 mai 2008, et -Vit- en a tiré QTGMC en 2010, avec ce
qu'offrait AviSynth : MVTools, masktools, RemoveGrain. Une bonne part de la
structure vient de ces briques, pas de l'algorithme.

- Les binomiales sont fabriquées par moyennes plates et Merge successifs (TR0), ou par
  deux MDegrain1 et deux Merge (TR1), faute d'un filtre temporel pondéré. Un seul passage
  pondéré calcule la même chose.
- Le flou gaussien est un redimensionnement détourné (vers w+ε), le maximum vertical un
  Maximum à masque de coordonnées.
- Les différences signées sont stockées comme des pixels, décalées du milieu, 128 sur 8 bits
  (MakeDiff, MergeDiff). Le long de la chaîne, l'image est arrondie à un niveau entier une
  vingtaine de fois.
- Le résultat d'une expression dépend du processeur. Le compilateur de std.Expr de
  VapourSynth R76 réordonne les formules et fusionne `a + b*c` en une instruction FMA
  quand le processeur la connaît : le réaffûtage `x + (x - y)·k` n'y est arrondi qu'une
  fois, contre deux sur un processeur plus ancien. Dès que k n'est pas exact en binaire
  (0,9 pour Fast avec SLMode=1), quelques pixels changent d'un niveau. Le port suit la
  machine de référence, qui a FMA3, et calcule ce produit-somme en f64, exact ici, pour
  le même résultat sur tout matériel.
- Les longueurs se règlent en silence. Chaque filtre de VapourSynth qui lit une image
  au-delà de la fin de son entrée reçoit la dernière, sans erreur. En InputType 2 ou 3,
  la source progressive est retissée en entrelacé à demi-cadence (une image pour deux),
  puis réinterpolée au double débit : sur 21 images, cela en fait 22, et sans
  ProgSADMask `ShufflePlanes` garde cette longueur jusqu'à la sortie. La dernière image
  retissée n'a qu'une trame, que `DoubleWeave` lit deux fois ; il marque alors l'image
  TFF, parce que `srctop == src1` compare deux pointeurs vers la même image et vaut
  vrai quel que soit l'ordre demandé. znedi3 suit cette marque : en BFF, les deux
  dernières images réinterpolées échangent leur trame gardée. SourceMatch réinterpole
  de la même façon : avec ProgSADMask, sa sortie a 22 images quand `edi` en a 21, et
  la dernière reçoit de KOBSF (Rep2) la correction de l'avant-dernière, parce que
  `MakeDiff(edi, stable)` garde la longueur de son premier clip. Le port reproduit
  tout cela, faute de quoi la fin d'un tel clip diffère.
- Chaque filtre MVTools exige son « super clip » : trois MSuper (recherche, edi, stable),
  qui interpolent chacun trois plans demi-pixel sur toute l'image.
- MCompensate (pour la limitation) et MDegrain1 (pour TR1) relisent chacun de leur côté
  les mêmes blocs compensés, avec les mêmes vecteurs.
- KOBSF coûte dix passes 3x3 et trois passes d'expression, et il est appelé deux fois.

### Le quart de pixel de MSuper

Le port accepte `SubPel=4`, qu'aucun préréglage de QTGMC n'emploie. La source de
MVTools v24 dit comment MSuper bâtit alors ses seize sous-plans (`mvpRefine`, dans
`MVFrame.cpp`). Chacun a sa place, fx + 4·fy, où (fx, fy) est sa position dans le
pixel, en quarts. Les trois demi-pixels, aux places 2, 8 et 10, viennent du filtre de
Wiener appliqué à tout le plan rembourré, exactement comme au demi-pixel ; les
douze autres sont la moyenne arrondie, (a + b + 1) >> 1, de deux plans voisins.

Un détail pouvait tout compromettre. Pour les places 3, 7, 11 et 15, l'un des
deux voisins est lu une colonne plus à droite, et MVTools n'écrit pas la
dernière colonne du plan ; pour 12 et 14, une ligne plus bas, et c'est la
dernière ligne qui reste vide. La page [`verification.md`](verification.md) raconte un
cas où la sortie de havsfunc dépend ainsi de la mémoire que VapourSynth recycle (`Overlap=0`). Ici, rien de
tel : MSuper remet son cadre à zéro avant de le remplir. Ces marges valent donc
0, comme la dernière ligne de 13 et de 15, moyennes de deux zéros, et le port
les écrit ainsi.

Le reste du port était déjà écrit pour toute précision : la recherche, son rayon
`PelSearch` au niveau fin, la compensation de MDegrain et de MCompensate, le
plan fin de MFlowBlur. Deux endroits seulement supposaient le demi-pixel,
l'adressage des sous-plans et la lecture des blocs dans la recherche. Tous deux
prenaient le même nombre pour le masque de la position dans le pixel et pour son
nombre de bits, ce qui ne tombe juste qu'au demi-pixel (1 et 1), pas au quart (3
et 2).

Le port rend les images de havsfunc, octet pour octet, sur les 31 cas de
`tools/cases/subpel.txt`. Ils couvrent `SubPel=4` dans les deux ordres de
trames, cinq préréglages, les huit recherches, `PelSearch` de 1 à 8,
`TrueMotion`, `PLevel`, `DCT` 1, 5 et 9, des blocs de 8 et de 32, `Lossless`,
`SourceMatch`, `InputType` et les trois `ShutterBlur`. Il les rend aussi sur des
sources en 4:2:0, en 4:4:4 et en gris (`tools/cases/formats.txt`), avec la
chroma dans la recherche comme sans elle. Le premier passage du banc a épuisé la
mémoire de la machine (11,8 Go) au vingt-troisième cas : au quart de pixel,
chaque clip de MSuper pèse seize fois l'image, et le processus de havsfunc
gardait tout son graphe pendant que le port calculait le même cas. Le banc le
libère maintenant dès que sa sortie est écrite.

## Le même calcul, plus directement

**Le mouvement d'abord**, puisque c'est là que passe le temps :
- les quatre analyses mesurent chaque mouvement deux fois. Les vecteurs de n vers n+1 et
  ceux de n+1 vers n décrivent le même déplacement, vu depuis l'une ou l'autre image ;
  MVTools les cherche séparément parce que ses filtres veulent des vecteurs attachés à la
  grille de blocs de l'image courante. Inverser un champ au lieu d'en chercher un second
  diviserait le travail par deux ; la qualité est à vérifier, car l'inversion laisse des
  trous là où un objet en masque un autre ;
- les vecteurs à distance 2 peuvent partir de l'enchaînement des vecteurs à distance 1,
  v(n→n+2) ≈ v(n→n+1) + v(n+1→n+2), au lieu de repartir du sommet de la pyramide ;
- MVTools n'emploie aucun prédicteur temporel. Les codeurs vidéo (H.264, HEVC) proposent
  depuis longtemps comme candidat le vecteur du même bloc dans l'image précédente : sur
  un mouvement régulier, la recherche converge presque aussitôt.

**Fusions exactes.** Même résultat aux arrondis près, vérifiable étage par étage contre
la référence :
- TR0 en un passage à cinq coefficients ;
- TR1 et la limitation en un seul passage OBMC : chaque bloc voisin est lu une fois et
  sert à la fois à bin1, à tMin et à tMax ;
- netteté, back blend et bornage en un passage, les flous séparables travaillant sur
  quelques lignes en mémoire ;
- KOBSF par minimum et maximum glissants verticaux, fusionnés avec ses expressions ;
- calcul en flottant, avec un seul arrondi, en sortie.

**Calcul matriciel.**
- NNEDI3 se prête au calcul matriciel : les fenêtres des pixels retenus par le pré-tri
  forment une matrice que l'on multiplie d'un coup par les 64 filtres, ce que les
  bibliothèques de multiplication de matrices font au plus près du processeur.

**Comportements à remettre en question.** Volontairement différents de QTGMC, à mesurer :
- DitherLumaRebuild suppose une source en niveaux TV (16-235). Sur une capture pleine
  échelle comme cette VHS (Y monte jusqu'à 255), tout ce qui dépasse 235 devient 255 dans
  le clip de recherche : la recherche de mouvement devient aveugle dans les hautes
  lumières, neige ou ciel. Il suffirait d'étirer selon la plage réelle, ou de ne pas
  étirer du tout, comme le script de -Vit-.

## Optimiser sans changer un octet

Le port a suivi une partie de ce programme, sous une contrainte plus stricte que « aux
arrondis près » : sa sortie reste identique, octet pour octet, à celle de havsfunc.
Chacun des arrondis de la référence à un niveau entier doit donc se retrouver à sa place, et
le calcul en flottant avec un seul arrondi, qui changerait des pixels, est exclu. Restent le
nombre de fois qu'on parcourt la mémoire, le travail fait pour rien et les instructions
employées.

On pourrait croire que le découpage en greffons coûte surtout des recopies d'images d'un
greffon à l'autre. Il n'en est rien : VapourSynth passe ses images par référence, et le
passage d'un filtre au suivant ne copie presque rien ; le port fait maintenant de même,
plan par plan. Le découpage coûte ailleurs, de trois façons. Chaque filtre relit et réécrit
l'image entière, et une image de la capture, 750 Ko en 4:2:2, fait trois fois le cache de
second niveau d'un cœur de ce portable (256 Ko) : d'un filtre au suivant, l'image
intermédiaire ne reste pas dans le cache le plus proche. Certains filtres calculent ce que
personne ne lit : sans ChromaMotion, la chroma du clip de recherche est calculée, puis
ignorée par MSuper et MAnalyse. Enfin, chaque greffon passe par ses propres tampons :
MDegrain et MCompensate écrivent chaque bloc compensé dans un tampon avant de l'ajouter à
l'OBMC, qui accumule l'image entière en 16 bits.

### Les fusions

Les étages que havsfunc enchaîne filtre par filtre se calculent en un passage, avec les
mêmes arrondis : TR0 (deux AverageFrames et un ou deux Merge), le clip de recherche (Merge
et Expr), le réaffûtage, les deux Merge de TR1, le bornage temporel et KOBSF. Chaque fusion
a son test contre la composition d'origine, sur des images tirées au hasard. La chroma
morte n'est plus calculée. L'OBMC n'accumule plus que la hauteur d'un bloc, et MDegrain
comme MCompensate y ajoutent leurs blocs sans tampon intermédiaire ; quand des blocs de 16
ou de 32 se recouvrent de moitié, ils se passent aujourd'hui de cette accumulation même
(« MDegrain et MCompensate, une bande à la fois »). MAnalyse retient les SAD déjà calculées
au départ de chaque bloc, où ses prédicteurs (zéro, global, médian, voisins) se confondent
souvent. La lecture commune des blocs par TR1 et par la limitation reste à faire.

Le super clip de MVTools montre le même gain sous une autre forme. MSuper écrit le plan
plein, le rembourre, puis calcule ses trois plans au demi-pixel en trois balayages de
l'image. Le port construit chaque plan ligne à ligne, rembourrage compris, sans le mettre
à zéro d'avance, et produit les trois plans au demi-pixel en un seul balayage : la ligne j
de chacun ne dépend que des lignes j - 2 à j + 3 du plan plein, encore dans le cache. La
réduction de la pyramide fait de même ses deux passes, verticale puis horizontale, ligne
par ligne.

### Les noyaux, un par un

Pour comparer un noyau du port à son greffon, il faut les mêmes images et les mêmes
conditions. `examples/kernels_bench.rs` fait tourner les noyaux du port sur un fil, sur
douze images de la capture ; un script fait de même avec les greffons, par l'API Python
de VapourSynth. Deux pièges ont faussé les premières mesures.

Le premier tient à la machine. Ce portable a deux cœurs de deux fils chacun : un autre
programme qui tourne sur le fil jumeau partage les unités de calcul du cœur, et une passe
entière s'en trouve ralentie de 10 % sans prévenir. Le banc garde donc, pour chaque appel
d'un noyau, son meilleur temps sur toutes les passes, puis somme ces minimums : il suffit
qu'une passe ait épargné chaque appel.

Le second tient à la mémoire. Le banc gardait vivants les super clips d'une passe, dont
MAnalyse a besoin ensuite, et les libérait tous à la fin. Le tas de Windows rendait alors
ces blocs au système, et la passe suivante les reprenait page par page, à quelque 3 µs le
défaut de page : MSuper y perdait près de la moitié de son temps. Le pipeline, lui, n'en
paie presque pas, parce que son cache libère une image quand il en crée une autre et que
le tas recycle la mémoire. (Celle des petites images, du moins : les grandes ont mené plus
tard à [la réserve](#la-réserve-de-mémoire).) On le vérifie en comptant : 197 000 défauts
de page pour 50 images de la capture, 200 000 pour 200, la montée vers la mémoire de pointe
et rien de plus. Le banc remplace désormais chaque super clip par celui de la passe suivante,
comme le cache. VapourSynth recycle de même les images de ses filtres : la comparaison est
juste.

En millisecondes, sur un fil, pour les douze images (MAnalyse : vingt appels à l'écart 1,
seize à l'écart 2), les deux bancs passés l'un après l'autre :

| Noyau | greffon | port |
|---|---|---|
| NNEDI3 (znedi3) | 105,2 | 97,9 |
| MSuper du clip de recherche | 11,8 | 6,4 |
| MSuper du clip `edi` | 20,5 | 7,2 |
| MAnalyse, écart 1 | 73,9 | 28,1 |
| MAnalyse, écart 2 | 61,1 | 24,5 |
| MDegrain1 | 19,0 | 11,4 |
| MCompensate | 17,0 | 4,5 |
| Flou gaussien de fmtconv, p = 2 | 14,9 | 4,1 |
| Flou gaussien de fmtconv, p = 5 | 14,3 | 4,0 |

NNEDI3 a demandé le plus de soin. Sur la capture, son prescreener n'envoie au réseau de
neurones que 8,5 % des pixels ; le temps allait donc aux trois étapes qui voient tous les
pixels : le prescreener lui-même, l'interpolation cubique des autres et la conversion en
octets. Elles suivent maintenant znedi3 (deux réseaux de quatre pixels par tour, une
cubique masquée sans branchement) en gardant l'ordre des opérations du calcul scalaire.
Deux retouches ont suivi : la collecte de la fenêtre, laissée au vectoriseur, faisait
neuf fois plus d'instructions que nécessaire, et s'écrit maintenant en intrinsèques comme
dans znedi3 ; les deux évaluations du prescreener partagent leurs lectures de poids. Le
port y gagne 7 % d'avance ; le détail est dans `docs/znedi3-port.md`. Les noyaux de
MVTools vont d'une fois et demie à près de quatre fois plus vite que ceux du greffon :
MSuper par ses balayages ligne à ligne, MAnalyse en jugeant ses vecteurs par rangées
(« La recherche du mouvement, une rangée d'un trait »), MDegrain et MCompensate en
composant l'image bande par bande (« MDegrain et MCompensate, une bande à la fois »). Le
flou gaussien de fmtconv, que havsfunc écrit en deux filtres (resample puis bitdepth), se
calcule ici d'un seul appel, en deux passes AVX2, trois fois et demie plus vite.

Le premier de ces relevés donnait 64 ms à MAnalyse et 22 à MDegrain1, à peine mieux que
les greffons, et l'on croyait savoir pourquoi : ils passeraient l'essentiel de leur temps à
lire la mémoire. Les deux sections citées racontent comment cette raison s'est effondrée.

### Compter les instructions : MAnalyse sous Intel SDE

MAnalyse a longtemps résisté. Plusieurs essais menés à l'aveugle, dont un traitement des
blocs par lots, n'y avaient rien donné, et la mesure elle-même ne guidait plus : d'une
passe à l'autre, le banc varie d'un ou deux pour cent, l'ordre de grandeur des gains
qu'on cherchait. Le chronomètre disait combien coûtait MAnalyse, pas où.

Intel SDE (Software Development Emulator) répond à cette question-là. Il exécute le
programme sous Pin, l'outil d'instrumentation binaire d'Intel (2005), et compte les
instructions de chaque bloc de base, ces suites d'instructions sans branchement qu'on
entre par la première et quitte par la dernière. Le compte est exact et ne dépend pas de
la charge de la machine : deux exécutions donnent les mêmes nombres. Son rapport
(`sde -mix`) range les blocs par adresse ; `tools/sde_mix.py` les rattache aux fonctions
par la table des symboles de l'exécutable, que Pin ne sait pas lire dans un binaire de la
chaîne GNU. Lancé avec `--only MAnalyse`, le banc des noyaux ne fait tourner que MSuper et
MAnalyse : le code que le compilateur met en ligne ne s'y mêle plus à celui des autres
noyaux.

Le profil a déplacé la question. La SAD d'un bloc de 16 x 16, 49 instructions en AVX2, ne
pesait qu'un cinquième des instructions ; le reste allait à l'essai du vecteur qui
l'entoure : son coût, l'adresse du bloc de référence (choix du sous-plan au demi-pixel,
vérifications), la table des SAD déjà calculées. Quatre retouches l'ont allégé sans
toucher aux décisions, puisqu'une SAD ne dépend que du vecteur : les fonctions d'essai
mises en ligne ; l'adresse calculée à partir de ce qui ne change qu'une fois par niveau ou
par bloc ; la table réservée au départ du bloc, car dans la recherche qui suit elle ne
retrouvait un point qu'une fois sur quinze, pour un coût de consultation supérieur aux
SAD épargnées ; et les bornes du bloc source vérifiées une fois, non à chaque ligne.
MAnalyse passe de 1 341 à 1 093 millions d'instructions, et de 75,8 à 64,0 ms à l'écart 1
(-15,5 %).

Le compte d'instructions n'est pas le temps, et SDE le montre aussi. Un binaire d'essai
compilé tout entier pour AVX2, où la SAD se met en ligne dans la recherche, retire encore
4 % des instructions, mais ne gagne que 2,7 % de temps à l'écart 1 et 1 % à l'écart 2 : les
instructions retirées, des appels et des vérifications, s'exécutaient en parallèle du
calcul sans le retarder. La méthode dit où se fait le travail ; le chronomètre seul dit
ce qu'il coûte.

Pour refaire le profil, avec les entrées du banc décrites dans son en-tête (une passe
suffit, le compte ne varie pas) :

    sde -hsw -mix -top_blocks 400 -omix mix.txt -- target/release/examples/kernels_bench.exe \
        SOURCE.y4m dlr.y4m edi.y4m 12 1 --only MAnalyse
    python -I tools/sde_mix.py mix.txt target/release/examples/kernels_bench.exe

### Le même code, compilé deux fois

Le binaire doit tourner sur tout processeur x86-64, dont le jeu d'instructions de base
s'arrête à SSE2 : des vecteurs de 16 octets. Les gros noyaux choisissaient déjà à
l'exécution une version AVX2, aux vecteurs deux fois plus larges, mais pas les étages
légers qui les relient. Pour savoir ce qu'on y perdait, un binaire d'essai compilé tout
entier pour AVX2, donc inutilisable sur un processeur plus ancien, a servi de borne : 6 %
de calcul en moins sur le pipeline, presque tout dans ces étages légers.

Le module `simd` emprunte la solution des compilateurs C, le « multiversioning » : GCC 6
l'a rendu simple en 2016 avec l'attribut `target_clones`, et le crate Rust `multiversion`
en offre l'équivalent. Une fonction existe en deux exemplaires compilés du même code, la
version de base et une version AVX2, derrière un aiguillage qui interroge le processeur.
Seule la largeur des vecteurs change, pas le résultat : Rust ne contracte jamais a·b + c
en une instruction FMA et ne réassocie pas les sommes flottantes. Le module sert aux
fonctions de ligne des étages fusionnés, aux opérations point à point sur deux ou trois
plans, aux filtres 3x3, au bob et à KOBSF. Mesurés étage par étage, le bob, les deux
binomiales et le clip de recherche vont deux fois plus vite, le réaffûtage et le bornage
temporel 1,6 à 1,8 fois, KOBSF 1,15 à 1,5 fois ; le pipeline consomme 3,6 % de calcul en
moins. KOBSF et les étages fusionnés ont reçu depuis des noyaux à eux ; le module sert
encore aux autres.

Deux leçons en sont sorties. L'aiguillage doit porter sur une fonction de ligne nommée,
pas sur la boucle générique qui appelle une fermeture : rien ne garantit que le
compilateur recopie la fermeture dans l'exemplaire AVX2, et plusieurs étages n'en
profitaient pas. Et AVX2 n'accélère pas tout : une table de correspondance
(DitherLumaRebuild) devient en AVX2 une suite d'instructions de collecte, plus lentes ici
que de simples lectures d'octets ; elle reste dans la version de base.

Une troisième est venue plus tard, et elle a coûté. Dans le filtre au demi-pixel de MSuper,
les six registres se chargeaient par `tranches.map(|s| ...)`, une ligne de Rust très
ordinaire. Le jour où la fonction qui l'appelle a grossi, parce qu'on lui ajoutait les deux
autres filtres de MSuper, le compilateur a cessé d'y incorporer cette petite fermeture.
Chaque chargement de registre est devenu un appel de fonction, et MSuper a mis le double de
son temps, sans qu'un octet de sortie change ni qu'une ligne du filtre ait bougé. Aucun test
ne pouvait le dire ; c'est la mesure, refaite avant de conclure, qui a montré 5 % de calcul
en trop sur le pipeline, et l'échantillonnage du programme qui a montré où. Les six lectures
sont maintenant écrites une à une. Dans la boucle la plus profonde, il ne faut rien laisser
que le compilateur ait la liberté de sortir ; et l'on mesure après chaque changement, même
quand il ne touche pas au calcul.

Les noyaux écrits depuis suivent le même modèle : MDegrain et MCompensate, KOBSF, les deux
passes du flou gaussien, les petits étages et la passe verticale des redimensionnements de
zimg ont une version de base et une version AVX2, choisie à l'exécution. Reste à s'assurer
que la version de base ne demande rien de plus que SSE2, et qu'elle rend les mêmes octets.
Ce portable a AVX2 et FMA : il ne peut pas le vérifier seul. Intel SDE émule le processeur
qu'on lui nomme, CPUID compris, et arrête le programme à la première instruction que ce
processeur n'aurait pas. Sous un Pentium 4 Prescott émulé (SSE3, ni AVX ni FMA), la
batterie d'identité rapide (les onze préréglages, la capture, les réglages de netteté) et
vingt-deux cas choisis pour couvrir les autres noyaux (EEDI3, sept des dix modes de DCT,
par FFTW et par SATD, les blocs de 4 à 128, les autres formats, les modes sans perte)
rendent les octets de la référence ; sous un Sandy Bridge (AVX sans AVX2) et sous un
Haswell, dix cas de plus font de même. Un témoin compilé tout entier pour AVX2 est arrêté
dès sa première instruction AVX : le contrôle était bien actif. Chaque cas se lance ainsi,
puis sa sortie se compare à celle de la référence (`-snb` pour le Sandy Bridge, `-hsw` pour
le Haswell) :

    sde -p4p -- target/release/qtgmc.exe entrée.y4m sortie.y4m TFF=True Preset=Slower

L'émulation se paie : six images en Slower prennent 11 s au lieu d'une demi-seconde.

### La recherche du mouvement, une rangée d'un trait

Le port a d'abord cherché le mouvement comme MVTools, un vecteur après l'autre, et il allait
au même pas. MVUtensils, la refonte de MVTools dont se sert vs-jetpack, garde le même
algorithme et allait bien plus vite. La différence ne tenait donc qu'à l'écriture, et cette
écriture se lit, comme celle de x264, dont MVTools a repris l'hexagone : toutes deux sont
libres, sous la GPL 2 ou ultérieure.

Suivons un bloc au niveau le plus fin, avec les réglages de Slower. MVTools essaie sept
vecteurs de départ, puis les six points d'un hexagone, puis les huit d'un carré : vingt et
un essais, toujours les mêmes et dans le même ordre. Il les juge l'un après l'autre, et
chacun paie ses vérifications, l'adresse de son bloc, l'appel de la SAD, sa comparaison. La
transcription faisait de même. Mais puisque ce chemin est connu d'avance, on peut l'écrire
d'un trait. `search_row` mène toute une rangée de blocs dans une seule fonction AVX2, garde
en registres le bloc source et la fenêtre de recherche, et juge les points par lots de huit.

Le résultat ne peut pas changer, et la raison en est simple. MVTools retient un vecteur
quand il est strictement moins cher que tous les précédents. Au bout de huit essais, il
tient donc le moins cher et, à coût égal, le premier : c'est ce que donne le minimum des
huit coûts, le rang départageant les égalités. Ses abandons en cours de route n'y changent
rien, car aucun terme d'un coût n'est négatif : un vecteur que son éloignement condamne à
lui seul le reste une fois sa SAD ajoutée. Restent les blocs qui sortent de l'ordinaire : un
vecteur au bord de sa fenêtre, un éloignement qui ferait déborder les produits, une SAD si
mauvaise que MVTools recommence plus largement. `search_row` les rend, avant d'en avoir rien
écrit, à `search_block`, la transcription, qui les reprend depuis le début. C'est elle qui
fait foi. Elle mène aussi, seule, les autres réglages (les blocs de 4, de 8 ou de 64, les
autres recherches, la SATD) et les processeurs sans AVX2.

L'essentiel du gain vient d'idées empruntées :

- x264 compare le bloc source à trois ou quatre blocs de référence en une passe
  (`sad_x3`, `sad_x4`). Le port va un peu plus loin : deux blocs décalés d'une ou deux
  lignes ont presque toutes leurs lignes en commun, et chaque colonne de points se
  calcule en ne lisant qu'une fois chaque ligne.
- x264 range le numéro du candidat dans les bits bas de son coût. Un seul minimum donne
  alors le coût et le vecteur, et le premier l'emporte à égalité.
- x264 et MVUtensils écartent les vecteurs de départ répétés. Sur trois passages de la
  capture, il n'y en a en moyenne que 1,9 à 3,5 distincts sur sept au niveau le plus fin,
  et 1 à 2,1 aux autres. Sauter un doublon peut toutefois changer le choix, car zéro et le
  vecteur global paient chacun leur pénalité, et les voisins leur éloignement : le port ne
  calcule la SAD qu'une fois, mais la donne à toutes les places qui l'attendent, et chacune
  paie son dû.
- MVTools et MVUtensils ne regardent la chroma que si la luma n'a pas déjà condamné le
  vecteur. Le port applique la règle au lot entier.

Deux économies ne viennent pas de MVTools. U et V sont entrelacés dans le super clip de
recherche, comme dans le format NV12 des cartes vidéo, où x264 range lui aussi ses images :
les deux blocs de chroma d'un vecteur n'en font plus qu'un, que lisent les noyaux de la luma.
Et l'interpolation des vecteurs d'un niveau au suivant, quatre poids par bloc dans MVTools,
se fait en mêlant d'abord les rangées, puis les colonnes.

En millisecondes par recherche, sur un fil, entre deux images voisines du clip de recherche
(28 images, au mieux de sept passes) :

| Recherche | Luma seule | Avec la chroma 4:2:2 |
|---|---|---|
| MVTools v24 | 3,46 | 28,6 |
| Port, un vecteur après l'autre | 3,44 | 7,60 |
| Port, par rangées | 1,52 | 2,78 |

Sur ce passage et sur deux autres, la recherche par rangées va 2,3 fois plus vite que la
transcription sur la luma, 2,4 à 2,7 fois avec la chroma. Le compte d'instructions du banc
(`--only MAnalyse`, douze images, une passe) tombe de 1 109 à 458 millions sur la luma, et
de 2 591 à 805 avec la chroma.

Deux mesures ont contredit le raisonnement. Les doublons du départ semblaient trop rares
pour valoir une comparaison ; il a suffi de les compter sur la capture pour voir qu'ils en
faisaient la moitié et plus. À l'inverse, précharger les blocs suivants gagne 8 à 12 % sur
un fil, et en perd au moins autant sur quatre : chaque cœur du portable mène deux fils, le
second occupe déjà les attentes du premier, et les instructions ajoutées ne font plus que
coûter. Le juge est donc l'usage réel, quatre fils.

Trois tests confrontent les deux chemins, vecteur par vecteur. Le premier mène toute la
recherche sur une image faite pour les prendre en défaut : une texture qui glisse, un aplat
où tous les vecteurs se valent, du bruit, un damier qui s'inverse, une case qui passe du
noir au blanc. Mais un test qui passe ne prouve rien tant qu'on ne l'a pas vu échouer. On a
donc abîmé la recherche à une trentaine d'endroits, un seul à la fois : un rang inversé, un
arrondi oublié, une borne trop large. Deux de ces dégâts ne changent rien au résultat, par
construction ; trois autres passaient inaperçus. Il a fallu deux tests de plus, l'un qui
part de vecteurs tirés au hasard, à des distances choisies pour que leur produit par lambda
déborde juste assez pour retomber à zéro, l'autre qui pose un bloc seul à quelques pas du
bord de sa fenêtre et l'attire au-dehors. Tous les dégâts qui comptent sont maintenant vus.
C'est l'idée des tests de mutation (DeMillo, Lipton et Sayward, 1978), faite ici à la main.

### MDegrain et MCompensate, une bande à la fois

La recherche du mouvement allégée, MDegrain devenait le premier poste de temps : trois appels
par image en Slower, un cinquième du calcul. On le croyait au bout de ses gains. Il allait au
pas du greffon, et l'explication semblait toute trouvée : son temps passait à lire les blocs
de référence, que rien n'accélère. Pinterf, qui entretient MVTools, avait conclu de même en
2021 après un essai d'AVX2 (« memory transfer is bottleneck »). C'était vrai de cette façon
d'écrire, non de toutes. Le port lit aujourd'hui les mêmes blocs, et MDegrain y met 42 % de
temps en moins.

Suivons un pixel. Avec des blocs de 16 qui se recouvrent de moitié, il appartient à quatre
blocs. MVTools les calcule un par un, les multiplie par leur fenêtre et les ajoute à un tampon
de mots de 16 bits ; pour chaque pixel, ce tampon est lu et récrit quatre fois, puis relu une
dernière fois pour donner un octet. Le temps se perdait là, dans les allées et venues du
tampon. Or ces quatre blocs sont connus d'avance : deux de la rangée du dessus, deux de celle
du dessous. Autant composer le pixel d'un coup.

neo-mv, une réécriture de MVTools parue en septembre 2026 (GPL 2 ou ultérieure), compose
ainsi son MCompensate. Le port étend le procédé à MDegrain (`src/mvtools/strips.rs`). Une
bande haute d'un demi-bloc se remplit de gauche à droite : à chaque pas, le noyau prend les
deux blocs superposés, ajoute leur moitié gauche à ce que les deux précédents ont laissé,
écrit la tuile, et garde leur moitié droite pour la suivante. L'ordre des boucles décide de
tout. Menée tuile par tuile, sur toute sa hauteur, la bande garde trop de choses à la fois
pour les seize registres du processeur : on n'avait fait que changer de tampon, et le premier
essai n'a rien gagné. En avançant de quatre lignes à la fois sur toute la largeur, la moitié
gardée tient dans deux registres.

Deux idées font le reste. La première est dans les poids. L'instruction `pmaddubsw`
multiplie trente-deux octets par autant de poids et additionne les produits deux à deux,
mais un poids n'y dépasse pas 127, quand la source en pèse souvent plus, sur 256. On la
partage donc entre les références : chaque couple formé d'une part de source et d'une
référence pèse 128 au plus, sa somme tient sur 16 bits, et le résultat est exact. La seconde
prolonge l'emprunt au format NV12 : U et V sont entrelacés dans tous les super clips, et non
plus dans celui de la recherche seulement. Ils ne font qu'un bloc, aussi large en octets que
celui de la luma, et le même noyau les traite.

Le compilateur réservait une surprise. La même boucle compte 129 ou 165 instructions selon
que LLVM peut prouver, ou non, que la sortie ne recouvre pas les fenêtres. Quand il le peut,
il sort les fenêtres de la boucle, les élargit à 32 bits en croyant bien faire, et remplace
chaque multiplication par quatre instructions. Le noyau lui cache donc ce qu'il sait, et son
commentaire dit pourquoi.

La dernière surprise est venue en relisant ce noyau pour le rendre clair. Il menait ses deux
blocs de front : deux lignes de l'un, les deux mêmes de l'autre, et ainsi de suite. Avec six
images voisines, il lui fallait donc garder sous la main les adresses et les poids de douze
blocs, et les seize registres n'y suffisaient pas : il passait son temps à ranger et à
reprendre. Il pose maintenant un bloc en entier, puis l'autre. C'est plus simple à lire, et
moitié moins de poids suffisent à chaque instant. Avec des blocs de 16, MDegrain y perd 1 % à
deux références et y gagne 26 % à six ; avec des blocs de 32, il gagne 19 % à deux références,
21 % à quatre et 7 % à six (en cycles par bloc, sur un cœur, machine au repos).

Le même regard a servi ailleurs. KOBSF enchaînait sept ou huit filtres de VapourSynth, qui
rendent chacun une image ; il se calcule maintenant en cascade (`src/vs/kobsf/cascade.rs`), une
ligne à la fois, chaque étage ne gardant que huit lignes, et tout en octets. Le demi-pixel de
MSuper, un filtre (1, -5, 20, 20, -5, 1), est celui de la norme H.264, et l'écriture de x264,
trois `pmaddubsw`, lui va telle quelle.

En millisecondes par image de sortie, sur un fil, avec la commande conseillée (50 images de
la capture, médiane de sept passes) :

| Étage | Avant | Après |
|---|---|---|
| MDegrain (trois appels) | 7,3 | 4,2 |
| Réparation finale (Rep2) | 2,1 | 0,9 |
| Réparation du clip de recherche (Rep0) | 0,9 | 0,3 |
| MCompensate (deux appels) | 2,5 | 1,2 |
| MSuper (trois clips) | 3,8 | 2,7 |
| Image entière, avec les petits étages dont on parle ensuite | 35,0 | 24,0 |

Les autres grilles, celles des préréglages Very Fast à Draft, qui ne se recouvrent que d'un
quart, et celles des blocs de 8 ou de 64, gardent le calcul bloc par bloc. C'est lui qui fait
foi : un test lui confronte les bandes sur la luma et la chroma de chaque format, à deux,
quatre et six références, avec des poids nuls ou non et une image toute blanche, où les sommes
sont les plus grandes. Comme pour la recherche, on a abîmé le code pour éprouver les tests :
vingt-six dégâts, un seul à la fois, dans les bandes, dans KOBSF et dans leur aiguillage. Tous
ont été vus.

Il restait un peu à prendre à côté du noyau. SDE comptait 1 150 instructions par bloc dans
MDegrain1, et le noyau n'en faisait plus que la moitié (560). Le reste préparait les blocs : 140
pour leurs poids, 350 pour leurs adresses dans les deux références et pour la chroma qu'on
entrelaçait puis séparait, 75 pour recopier les lignes finies. Ce compte avait d'abord montré
autre chose : du code qui n'était pas le nôtre, la copie de mémoire du système. Une conversion
anodine, `.to_vec()` sur un tableau de plans, en recopiait la luma entière à chaque appel. Le
profil d'un noyau ne l'aurait jamais dit ; il fallait aussi compter ce qui se passe à côté.

Une part de ce reste est tombée plus tard, devant une question toute simple : où est l'image
courante ? Le noyau la veut avec U et V entrelacés, et des lignes espacées comme celles des
références. Le port la recopiait donc à chaque appel, ligne après ligne, pour lui donner cette
forme. Or elle existait déjà ainsi : c'est le premier niveau de son propre super clip, celui-là
même que lisent les images voisines quand elles la prennent pour référence. MDegrain l'y lit
maintenant. Et comme tous ces plans ont la même forme, ce qu'il faut pour trouver un bloc dans
l'un ne se calcule qu'une fois, et sert pour les autres. Un bloc de 16 à deux références coûte
ainsi 631 cycles au lieu de 683. Le super clip garde le clip dont il vient, et c'est lui seul
qu'on donne à MDegrain : on ne peut plus accoupler par mégarde deux images étrangères l'une à
l'autre.

La leçon vaut plus que le gain. Comparé au greffon, MDegrain paraissait fini. Comparé à ce que
l'arithmétique exige, il en était loin.

### Les petits étages, au pas de VapourSynth

Une fois la recherche, MDegrain et MCompensate allégés, un poste inattendu est monté au
premier rang : tout le reste. Hors MAnalyse, NNEDI3 et MDegrain, une vingtaine d'étages trop
courts pour qu'on s'y arrête, des mélanges, des bornages, des flous, des soustractions, des
super clips, prenaient ensemble 11 des 27 ms que coûte une image. Rapportés au pixel,
certains étaient lents : près de cinq cycles pour le réaffûtage, vingt fois ce que coûte la
copie d'un plan.

Prenons le plus simple, le Merge de VapourSynth : x + (y - x)·w, arrondi. Le port l'écrivait
de la façon la plus naturelle, un produit sur 32 bits, une constante d'arrondi, un décalage, et
s'en remettait au compilateur. VapourSynth l'écrit à la main (`merge_avx2.cpp`), avec une
instruction de 2006, `pmulhrsw`, qui calcule précisément (d·w + 0x4000) >> 15, seize pixels à
la fois. LLVM ne l'a reconnue dans aucune des écritures essayées ; il élargit tout à 32 bits
et fait le double du travail. Il fallait lire le code de VapourSynth.

Les autres étages sont des expressions, que std.Expr calcule en flottants, huit pixels par
instruction. Or, sur des octets et avec les constantes de QTGMC, presque toutes ont une
formule entière de même résultat. Une somme d'octets divisée par trois ou par cinq ne tombe
jamais au milieu de deux entiers : une valeur approchée du poids suffit donc à l'arrondir
juste, et c'est encore `pmulhrsw` qui le fait. De même pour les 0,49·d du clip de recherche,
où d ne dépasse pas sept. Un Merge de poids 0,5 est une moyenne de `pavgb`. La correction que
demande Precise, rapprocher un pixel d'un niveau, n'est qu'un bornage. Rien de cela n'est cru
sur parole : un test parcourt chaque formule sur tout son domaine, les 1 276 sommes de cinq
pixels et les 65 536 paires de valeurs. Seul le réaffûtage garde ses flottants, à cause de
sharpAdj que l'on choisit ; il emploie la vraie instruction FMA, celle de std.Expr, que le port
émulait en double précision même quand le processeur l'avait.

Deux étages écrivaient encore une image pour la relire aussitôt. La convolution du réaffûtage
ne lit que trois lignes de l'image qui la précède, et la passe verticale du flou gaussien que
huit de la passe horizontale : un anneau de trois et de neuf lignes, qui tient dans le cache
le plus proche, remplace ces images. Celle du flou, sur 16 bits, faisait 770 Ko.

VapourSynth gardait une dernière leçon. Ses images passent d'un filtre à l'autre par référence,
et le port croyait en faire autant, puisque ses étages se partagent les images. Mais un étage
qui ne traite que la luma rendait la chroma par une copie entière : 4,9 Mo par image de sortie,
pour des pixels que personne ne change. Les références se comptent maintenant plan par plan, et
un plan ne se copie que si l'on écrit dedans pendant qu'un autre le tient, la règle de
`getWritePtr`.

En millisecondes par image de sortie, dans les mêmes conditions que plus haut :

| Étage | Avant | Après |
|---|---|---|
| Réaffûtage | 1,2 | 0,5 |
| Flou gaussien du clip de recherche | 1,1 | 0,6 |
| Flou gaussien de la retouche (Sbb) | 1,1 | 0,5 |
| Bornage entre les images voisines | 0,7 | 0,3 |
| Moyenne de MDegrain1 (TR1) | 0,6 | 0,3 |
| Fin du clip de recherche | 0,6 | 0,1 |
| Moyenne du bob (TR0) | 0,5 | 0,2 |
| Différence et flou 3x3 de la retouche | 0,4 | 0,2 |

À quatre fils, le partage des plans ôte 4 % du calcul et 92 Mo de mémoire, ces noyaux
12 %, et 13 % sur Medium et Faster, où ils comptent davantage.

Trente fautes glissées dans ces lignes, une à la fois, ont éprouvé les tests comme plus haut.
Une seule passait : un bornage dont la marge, SOvs, n'est pas un nombre entier de niveaux. La
relecture en a trouvé une autre, bien réelle celle-là, que ni les tests ni la batterie ne
pouvaient voir. Le réaffûtage convertissait en entiers avant de borner ; au-delà de 2^31, la
conversion rend un nombre négatif, et une netteté démesurée donnait du noir où std.Expr donne
du blanc. Personne ne demandera jamais `Sharpness=100000000`, mais le port promet les octets
de havsfunc quel que soit le réglage. Les tests essaient désormais les deux cas. Une faute
volontaire n'éprouve que les endroits auxquels on a pensé.

### Ce que les codes des autres ont appris

Les idées qui ont le plus compté ici viennent d'ailleurs. Elles étaient écrites dans des
programmes libres, et il aurait mieux valu les lire avant d'optimiser qu'après. Le port est
sous licence GPL 2 ; il peut donc reprendre ce que permettent les licences de la première
colonne, à condition de le dire.

| Code | Licence | Ce qu'on y a pris |
|---|---|---|
| [x264](https://github.com/mirror/x264) | GPL 2 ou ultérieure | Comparer un bloc à trois ou quatre endroits d'un coup ; garder le coût et sa position dans un même nombre ; ranger U et V côte à côte ; le filtre au demi-pixel en trois `pmaddubsw` |
| [MVUtensils](https://github.com/myrsloik/mvutensils), le moteur de vs-jetpack | GPL 2 ou ultérieure | Ne juger qu'une fois un vecteur de départ qui se répète ; ne regarder la chroma que si la luma n'a pas déjà tranché |
| [neo-mv](https://github.com/HomeOfAviSynthPlusEvolution/neo-mv) | GPL 2 ou ultérieure | Composer d'un coup les quatre blocs qui se recouvrent, ce qu'il fait pour MCompensate et que le port étend à MDegrain |
| [VapourSynth](https://github.com/vapoursynth/vapoursynth) | LGPL 2.1 ou ultérieure | Partager un plan au lieu de le copier ; calculer un mélange en entiers par `pmulhrsw` |

D'autres ont été lus sans que rien n'en soit repris.
[dav1d](https://github.com/videolan/dav1d) (BSD) et
[svpflow1](https://www.svp-team.com/files/gpl/svpflow1-src.zip) (GPL 2) composent leurs
blocs d'une façon voisine. [La version de MVTools de
DTL2020](https://github.com/DTL2020/mvtools) (GPL 2) tient toute une petite recherche dans
les registres, mais une recherche exhaustive, que QTGMC ne fait pas. Celle de
[pinterf](https://github.com/pinterf/mvtools) (GPL 2) note, en 2021, qu'un MDegrain en AVX2
n'en vaudrait pas la peine, la mémoire étant le goulot, ce que nous avons cru nous aussi.
[NNEDI3 de jpsdr](https://github.com/jpsdr/NNEDI3) (LGPL 2.1) et
[vapoursynth-zip](https://github.com/dnjulek/vapoursynth-zip) (MIT) calculent leur réseau
en entiers de 16 bits, plus vite, mais ne rendent pas les mêmes octets ; les noyaux AVX2 de
[znedi3](https://github.com/sekrit-twc/znedi3) (GPL 2), eux, sont déjà ceux du port.
[RgTools](https://github.com/pinterf/RgTools) (MIT),
[zsmooth](https://github.com/adworacz/zsmooth) (MIT) et
[AviSynth+](https://github.com/AviSynth/AviSynthPlus) (GPL 2) n'apportent rien de plus aux
petits étages. Sur carte graphique, QTGMC existe en CUDA
([AviSynthCUDAFilters](https://github.com/nekopanda/AviSynthCUDAFilters)) et en OpenCL
([QSVEnc](https://github.com/rigaya/QSVEnc)), avec d'autres images en sortie, et en Vulkan
([emcodem](https://forum.doom9.org/showthread.php?t=187172)), au bit près ou presque ; ce que le
port confie à la carte est raconté dans [`carte-graphique.md`](carte-graphique.md). Reste
[vs-dfttest2](https://github.com/AmusementClub/vs-dfttest2), que sa licence GPL 3 interdit
de joindre à FFT3DFilter, qui est en GPL 2 sans « ou ultérieure ».

### Bilan

Les optimisations sont venues en trois vagues, mesurées chacune en alternant le binaire
d'avant et celui d'après, cinq passes chacun, sur 200 images de la capture. Voici ce que
chacune a ôté au calcul qui restait, avec la commande conseillée (`ThSCD1=300
ChromaMotion=False`) puis avec la chroma :

| Vague | commande conseillée | avec la chroma |
|---|---|---|
| Noyaux traduits des greffons, étages fusionnés, mémoire recyclée | -41 % | -34 % |
| La recherche par rangées | -22 % | -37 % |
| Bandes de MDegrain, plans partagés, petits étages en entiers | -31 % | -27 % |

Mis bout à bout, sur le même extrait, le port d'avant la recherche par rangées finissait en
9,7 s, et celui d'aujourd'hui en 4,8 ; avec la chroma, 14,6 et 6,6. La mémoire de pointe,
partie de 919 Mo avec la commande conseillée, est à 567. Les sorties n'ont pas changé d'un
octet : la batterie d'identité confronte le nouveau binaire à l'ancien sur plusieurs
centaines de cas, et le banc de débit vérifie, pour chacun des quinze réglages qu'il
mesure, les mêmes 40 images que havsfunc.

Face à havsfunc, ce banc donne l'avantage au port sur les quinze réglages : de 1,56 fois
en Ultra Fast à 5,4 fois en Slower, et 2,27 fois avec la commande conseillée. Ce qui reste
à gagner est connu. Avec cette commande, NNEDI3 pèse le plus, 30 % du calcul, devant les
quatre MAnalyse (22 %) et les trois MDegrain (16 %) ; c'est aussi le noyau qui a le moins
gagné sur son greffon. Le chemin des processeurs sans FMA est le plus coûteux : NNEDI3 y
émule chaque FMA en double précision pour rendre les octets de la référence, et le pipeline
va quinze fois moins vite. Les autres étages, réduits à SSE2, y prennent d'une fois et demie
à deux fois et demie leur temps. Avec SourceMatch, le port consomme six fois moins de calcul
que havsfunc, mais ne va que deux fois et demie plus vite : ses fils s'attendent. Restent
aussi la lecture commune des blocs par TR1 et par la limitation, et les blocs de chroma de
deux pixels de large (en blocs de 4). Le tube, lui, ne coûte presque rien (voir plus bas).

Plusieurs essais n'ont rien apporté et ont été retirés : deux accumulateurs dans la SAD de
MAnalyse, l'anneau et l'hexagone de sa recherche parcourus sur une table, la compilation
LTO, le préchargement des blocs dans MDegrain, et un mode AVX2 pour les blocs de 4 de
large, qui fait gagner 5 % à MDegrain1 mais perdre 7 % à MCompensate. Le traitement des
blocs par lots dans MAnalyse figurait dans cette liste, jusqu'à ce qu'on lise comment x264
s'y prend. Les auteurs des greffons avaient souvent trouvé le bon compromis. Les gains sont
venus de leurs versions rapides, traduites fidèlement, de ce que le découpage en greffons
séparait, et, pour MAnalyse, d'un profil exact, puis du code des autres.

### Le tube : un seul graphe

Le port lisait autrefois l'entrée standard par blocs de 200 images, chacun avec son
graphe et 14 images de contexte de part et d'autre. Il y perdait, croyait-on, un sixième
à un quart de son débit ; mais ce chiffre comparait le banc, qui mesure le débit établi
sur les 200 premières images d'un passage, à la chaîne complète, chronométrée sur 600.
Sur les mêmes 600 images de la capture, par la même méthode, la chaîne `ffmpeg | qtgmc`
ne perdait que 8 % sur le fichier : 5 % pour les blocs, le reste pour le décodage de
ffmpeg, qui dispute le processeur au port. La lecture de l'entrée standard elle-même ne
coûtait rien : en un seul bloc, elle allait aussi vite que le fichier.

Restait à savoir ce que coûte une frontière de bloc. Les images de contexte recalculées
n'en expliquaient qu'un cinquième. Un fil lecteur et des blocs enchaînés sans attendre que
le précédent se vide n'ont rien gagné de net (1 % sur la chaîne, 3 % perdus en lisant un
fichier sur l'entrée standard), pour 2,7 s de calcul et 0,47 Go de mémoire en plus. Le
compte des défauts de page a donné la réponse : 278 000 en un seul bloc, 636 000 en blocs
de 200, 1 176 000 en blocs de 100, soit environ 180 000 à chaque graphe reconstruit, et le
temps passé dans le noyau suit (0,7, 1,6 puis 2,7 s). Un graphe neuf repeuple ses caches
en mémoire neuve, page par page, comme le banc des noyaux l'avait montré pour MSuper.
Chevaucher deux graphes ne faisait qu'aggraver ce coût : l'un ne pouvait plus recycler la
mémoire de l'autre.

Le remède était donc de ne plus reconstruire. Un seul graphe traite désormais tout le
flux, comme VapourSynth traite un fichier. Sa source annonce une longueur sans fin et sert
les images depuis une fenêtre glissante ; une image n'est lancée qu'une fois lues les 14
qui la suivent, si bien qu'aucune n'atteint la fin du flux, la seule chose que ce graphe
ignore. Quand le flux s'arrête, sa longueur enfin connue, un graphe de queue rend les
dernières images avec 14 images de contexte devant elles. (Le débruitage, porté depuis,
regarde une image plus loin : la marge est maintenant de 16.) Ce partage est sûr parce que
rien, dans le graphe, ne lit la longueur d'un clip hors de ses derniers indices : une
demande au-delà de la fin ramenée à la dernière image, les deux dernières échangées dans
un cas de havsfunc, le compte d'un SelectEvery. Un fil lit l'entrée pendant le calcul, et
la fenêtre oublie les images qu'aucune image en vol ne peut plus demander.

Sur 600 images de la capture, en passes alternées, la chaîne passe de 34,25 s à
32,96 s, et ses défauts de page de 622 000 à 345 000 ; le fichier seul prend 31,64 s. Le
tube ne coûte plus que 4 %, dont la moitié revient au décodage de ffmpeg, que havsfunc
paie aussi dans BestSource. La batterie d'identité le vérifie sur seize cas de flux, fins
de flux de part et d'autre de la marge et longueur impaire en progressif compris, tous
identiques au binaire de référence.

Restait la mémoire : 853 Mo de pointe par l'entrée standard, contre 662 pour le fichier,
alors que la fenêtre ne garde que quelques dizaines d'images. Le pic venait de la fin du
flux. Le graphe de queue y remplissait déjà ses caches pendant que le graphe principal
finissait ses dernières images : deux graphes vivaient ensemble, comme dans l'essai des
blocs chevauchés. Désormais, une image d'un autre graphe attend que celles du précédent
soient toutes remises, et le premier rend sa mémoire avant que le second ne remplisse la
sienne. Le pic tombe à 685 Mo, 689 derrière ffmpeg, soit la fenêtre de lecture de plus
que le fichier, et le temps ne bouge pas (32,34 s contre 32,35 par l'entrée standard).

### Ce que garde chaque étape

Une moyenne de cinq images relit chacune d'elles cinq fois. Si l'on n'en gardait rien, tout
se referait cinq fois, et le travail des étapes d'avant avec. Il faut donc garder des
résultats. Mais combien ?

On a longtemps répondu par un nombre : les 24 derniers, sur toutes les machines ; puis, dans
la 0.5.0, deux par fil, quitte à en garder davantage si l'on redemandait un résultat perdu.
Une cassette s'en accommodait. Mais un lecteur de doom9 posa cette version sur un film 4K,
dans DaVinci Resolve. Une image y pèse vingt fois celle d'une cassette, il y a des dizaines
d'étapes, et chacune tenait ses huit à vingt-quatre résultats. La mémoire manqua, et Resolve
se ferma.

C'est que la question était mal posée. Il ne fallait pas demander combien de résultats
garder, mais jusqu'à quand. Un flou posé sur un autre ne lit le sien qu'une fois, et
personne n'en aura plus besoin ; la moyenne de cinq images attend de chacune cinq lectures.
Le bon moment pour oublier un résultat, c'est son dernier usage.

Reste à le connaître d'avance, et il dépend des réglages de bien des façons. Plutôt que de
le calculer, on regarde faire. Avant le film, la chaîne est montée une première fois sur de
minuscules images grises. On lui en fait rendre quelques-unes, en comptant ce qui est
demandé à chaque étape, puis on la remonte pour de bon, avec ces notes. Cette répétition
prend une cinquantaine de millisecondes avec `Slower`.

Un changement de plan trompe ce compte. On y regarde moins loin que d'habitude, et un
résultat attendrait toujours un lecteur qui ne viendra pas. L'étape a donc noté aussi,
pendant la répétition, de combien de rangs on revient en arrière : au-delà, elle oublie.

Ce second nombre nous a montré une faute que personne n'avait vue. Quand on rend la cadence
de la source (`FPSDivisor=2`), chaque image rendue fait avancer le calcul de deux rangs.
Vingt-quatre images menées de front en couvrent donc quarante-huit, et l'étape n'en gardait
que vingt-quatre : presque tout se refaisait. Les images étaient justes, et ce portable n'en
montrait rien, car ses quatre fils n'en mènent que huit. Il suffisait de lui faire mener le
travail d'une plus grosse machine. Voici cent images du match de football de
[`verification.md`](verification.md), rendues ainsi avec `Slower` :

| Fils | la 0.5.0 | maintenant |
|---|---|---|
| 4 | 4,5 s et 372 Mo | 4,2 s et 135 Mo |
| 8 | 12,8 s et 666 Mo | 4,4 s et 266 Mo |
| 12 | 20,4 s et 847 Mo | 4,3 s et 405 Mo |

Ce portable n'a que quatre fils à donner : lui en demander douze ne peut rien accélérer.
Mais cela ne devait rien ralentir non plus.

Chez un hôte, les images se demandent dans le désordre, et il faut encore d'autres
précautions. [`greffons.md`](greffons.md#plusieurs-images-à-la-fois) les raconte.

### La réserve de mémoire

Garder moins a un revers. Un résultat qu'on oublie rend sa mémoire, et il faut en reprendre
pour le suivant.

Quand l'étape passa de 24 résultats à deux par fil, la mémoire fut divisée par trois, mais
le film prit de 3 à 7 % de temps en plus, et ce n'était pas dans nos noyaux. C'était encore
le système. Sur 400 images, les défauts de page
passaient de 130 000 à 416 000. On a dit plus haut que le pipeline n'en payait presque pas,
parce que le tas recycle la mémoire : ce n'était vrai que d'une petite image, et tant que
beaucoup d'autres restaient en vie. Au-delà d'un mégaoctet, le tas de Windows ne recycle
rien : il [demande chaque bloc au système][heapcreate], et le lui rend aussitôt libéré. La
luma d'une image de 1080i en fait deux. Un huitième du temps du processeur y passait, dans
les versions publiées comme dans celle-ci.

Le remède est connu, et les logiciels de vidéo l'ont presque tous. ffmpeg a son
[AVBufferPool][avbufferpool], dont la documentation donne justement les images pour exemple,
et VapourSynth son MemoryUse. Le port a maintenant `src/pool.rs`. La mémoire d'un plan
qu'on oublie ne retourne plus au système : elle attend, et le prochain plan de la même
taille s'y écrit. La réserve garde au plus la moitié de ce qui sert. Quand un film finit,
elle se vide donc avec lui, et le logiciel de montage qui tenait le greffon retrouve sa
place.

Voici ce qu'elle a changé dans la 0.5.0, sur le même match et le même portable. Les deux
programmes sont passés à tour de rôle, et l'on garde le meilleur de six passages. Le premier
nombre est celui d'avant, le second celui de la 0.5.0 :

| Réglages | Bits | Images | Mémoire (Mo) | Défauts de page | Temps (s) |
|---|---|---|---|---|---|
| ordinaires (`Preset=Slower`) | 8 | 400 | 504 et 168 | 133 000 et 44 000 | 10,42 et 10,04 |
| | 16 | 100 | 1 007 et 328 | 293 000 et 86 000 | 4,76 et 4,42 |
| `Preset=Faster` | 8 | 800 | 228 et 77 | 60 000 et 21 000 | 4,04 et 3,98 |
| | 16 | 100 | 453 et 151 | 119 000 et 41 000 | 1,61 et 1,49 |

Depuis que chaque étape oublie à temps, il en faut encore moitié moins : 84, 174, 42 et
75 Mo pour ces quatre lignes, dans le même temps.

Avec huit fils au lieu de quatre, le premier de ces films prend 145 Mo, et 209 avec douze :
la mémoire suit le nombre d'images menées de front.

Elle suit aussi leur taille, et c'est en haute définition qu'on y gagne le plus. Un film
1080i de 8 bits prenait 2,5 Go avec les réglages ordinaires, puis 0,83 dans la 0.5.0 ; il en
prend 0,43. Le même en 16 bits en prenait 5, puis 1,7 ; il en prend 0,87. Ce portable
n'aurait pas pu mener le premier de ces essais sans gêner tout le reste : on les a confiés
aux machines de GitHub, avec quatre fils chacune.

Il ne reste que les pages qu'on touche pour la première fois. Les spectres de FFT3DFilter,
dont se servent les deux préréglages les plus lents, ne passent pas par la réserve : ce ne
sont pas des plans, et l'on n'y gagnerait qu'un ou deux centièmes. Quant à arrondir la
taille des blocs, ou à décaler leurs débuts pour que deux plans ne se disputent pas les
mêmes places du cache, le calcul y perdait dans le premier cas, et n'y gagnait rien dans le
second.

En 32 bits, les adresses sont comptées, et le greffon en laisse 256 Mo à son hôte
([`greffons.md`](greffons.md#en-32-bits)). Du moins il le croyait. Dans VirtualDub2, sur une
cassette, on n'en a trouvé que 68, puis 2. C'était encore ce tas, avec le défaut inverse.
Au-dessous de 508 Ko, il garde pour lui les blocs qu'on lui rend, et les plans d'une
cassette sont tous plus petits : le greffon rendait sa mémoire, et l'hôte ne la retrouvait
pas. `src/memory/heap.rs` demande maintenant les blocs de 64 Ko et plus droit à Windows, et
les lui rend de même. Comme la réserve les fait resservir, il en demande peu, et le temps
n'a pas bougé.

[heapcreate]: https://learn.microsoft.com/en-us/windows/win32/api/heapapi/nf-heapapi-heapcreate
[avbufferpool]: https://ffmpeg.org/doxygen/trunk/group__lavu__bufferpool.html

## La détection de changement de scène

Prenons deux minutes d'un passage agité de la capture. Le filtre `scdet` de
ffmpeg, qui compare chaque image à la précédente sans chercher le mouvement, y
relève six changements nets. Les filtres de MVTools, avec les réglages par défaut
de QTGMC, en déclarent 361 rien que pour les vecteurs vers la trame précédente.

L'écart vient de la façon dont MVTools décide. MDegrain et MCompensate examinent
chaque champ de vecteurs : un bloc est « changé » si sa SAD dépasse ThSCD1, 180
pour un bloc de 8x8, que MVTools met à l'échelle du bloc et de la chroma (1 440
pour un bloc de 16 en 4:2:2, soit 2,81 par pixel) ; si plus de ThSCD2/256 des
blocs (98/256, 38 %) sont changés, l'image voisine est écartée tout entière. Or,
dans le clip de recherche de cette capture, la SAD médiane d'un bloc vaut déjà 2,0
à 2,2 par pixel selon les passages, et un bloc sur dix dépasse 3,1 à 3,2. Le
bruit de la bande porte donc une image ordinaire aux trois quarts du seuil ; un
mouvement de caméra suffit à franchir le reste. Les déclarations ne tombent pas au
hasard : 80 % des trames dans les cinq premières secondes, où la SAD médiane monte
à 2,8, et presque aucune dans les moments calmes.

Sur cinq minutes (ces deux-là, et trois autres prises plus loin dans la capture,
soit 15 000 trames et 30 000 comparaisons à chaque écart), voici les champs
déclarés loin de tout vrai changement (à plus de trois trames d'une image que
ThSCD1=400 déclare encore), selon ThSCD1 :

| ThSCD1 | une trame d'écart | deux trames d'écart |
|---|---|---|
| 180 (défaut) | 2 364 (7,9 %) | 6 090 (20,3 %) |
| 200 | 649 | 2 336 |
| 250 | 29 | 313 |
| 300 | 0 | 65 (0,22 %) |
| 400 | 0 | 2 |

La proportion varie d'un passage à l'autre, mais pas le constat : à 180, entre
trames voisines, de 2 % des comparaisons dans l'un à 17 % dans un autre ; à 300,
aucune nulle part.

Des douze événements que `scdet` relève sur ces cinq minutes (aucun dans la
dernière), MVTools en déclare dix jusqu'à ThSCD1=400 ; à 500, une partie des
champs qu'ils touchent cesse déjà d'être déclarée. Les deux autres événements sont
faibles : l'un suit de 80 ms un changement déjà déclaré, l'autre ouvre le passage
agité, celui où la SAD médiane est la plus haute, comme lors d'un mouvement de
caméra, auquel `scdet` réagit aussi puisqu'il ne compense pas le mouvement. À
l'inverse, dans la dernière minute, MVTools déclare jusqu'à ThSCD1=500 un
changement que `scdet` ne relève pas, de lumière ou de couleur peut-être ; il
reste détecté à 300. Entre le bruit de la bande et les vrais changements, la marge
est large, et 300 s'y place avec du jeu des deux côtés.

Ce que coûte une fausse déclaration se lit dans le pipeline. L'image voisine
écartée ne compte plus dans les binomiales de TR1 ni dans le lissage de TR2.
Surtout, MCompensate rend alors l'image elle-même au lieu de la voisine
compensée : la limitation temporelle du renforcement (SLMode=2 dans Slower) borne
le résultat entre le minimum et le maximum de trois images identiques, et le
renforcement disparaît. Sur les douze premières secondes du passage, l'estimateur
de bruit d'Immerkær, qui mesure toute l'énergie de haute fréquence, vaut 0,69 sur
les trames déclarées contre 0,93 sur les autres ; avec ThSCD1=300, ces mêmes
trames montent à 1,20, au niveau de leurs voisines renforcées. Et comme les
déclarations s'allument et s'éteignent d'une trame à l'autre, la sortie par défaut
alterne trames nettes et trames molles : son énergie saute en moyenne de 3,6 %
d'une image à la suivante (9 % pendant deux secondes), contre 1,2 % avec
ThSCD1=300, le niveau qu'ont les deux réglages sur un passage calme. Sur ces
douze secondes, 353 images sur 600 diffèrent entre les deux réglages.

La chroma est pour beaucoup dans ces fausses déclarations. Slower cherche le
mouvement sur la luminance et la chroma (ChromaMotion) : la SAD d'un bloc
additionne alors 256 échantillons de chaque, et le seuil double en proportion, le
même par échantillon. Or, d'une trame à la suivante compensée, la chroma de cette
capture varie davantage que la luminance, environ 2,8 niveaux par échantillon
contre 1,8, alors qu'elle porte moins de détail : d'une ligne à l'autre d'une
trame, elle varie deux fois moins (écart moyen de 2,1 pour Cb et 1,8 pour Cr,
contre 4,3 pour la luminance, dans un autre passage). Elle rapproche donc la SAD du
seuil sans rien apporter à la mesure du mouvement. Sur les deux mêmes minutes, avec
`ChromaMotion=False` :

| ThSCD1 | bVec1, avec chroma | bVec1, sans | bVec2, avec chroma | bVec2, sans |
|---|---|---|---|---|
| 180 (défaut) | 341 | 48 | 1 087 | 414 |
| 200 | 98 | 4 | 317 | 165 |
| 250 | 0 | 0 | 23 | 21 |
| 300 | 0 | 0 | 0 | 0 |

(champs déclarés à plus de trois trames d'un événement, sur 6 000.) Les vrais
changements sont les mêmes des deux côtés : huit images que bVec1 déclare encore à
ThSCD1=400, et qui recouvrent tous les événements de `scdet`, sauf celui qui ouvre
le passage ; à 500, sans la chroma, MVTools en garde même un peu plus. Sans la
chroma, la SAD médiane tombe de 2,2 à 1,7 par échantillon et l'analyse va 1,8 fois
plus vite ; QTGMC entier, 1,3 à 1,4 fois dans le port, 3 fois dans havsfunc, qui
passe les deux tiers du temps de Slower à préparer et chercher le mouvement sur la
chroma. Le défaut de 180 reste trop bas pour les vecteurs à deux trames d'écart :
ThSCD1=300 demeure nécessaire, et `ChromaMotion=False` s'y ajoute sans rien
retirer de ce qu'on a pu mesurer. Sur les cinq minutes entières, les deux ensemble
laissent 12 fausses déclarations entre trames voisines (0,04 %) et 152 à deux trames
d'écart (0,5 %), groupées en quatorze endroits des deux dernières minutes.

Une autre part vient de havsfunc lui-même. Il étire les clartés du clip de recherche,
ce que le script de -Vit- ne faisait pas, et n'a pas étiré les seuils : la même
différence y pèse 17 % de plus. Sans cet étirement, ThSCD1=180 ne se tromperait que
sur 1,3 % des comparaisons entre trames voisines au lieu de 7,9 %, et sur 5,5 % à deux
trames d'écart au lieu de 20,3 %. Le détail est dans `docs/ecarts.md`, « L'étirement
des clartés ».

Pour refaire la mesure sur une autre capture (numpy requis) :

    ffmpeg -ss 300 -i capture.avi -t 120 -vf crop=688:560:12:8 -f yuv4mpegpipe seg.y4m
    qtgmc seg.y4m seg.vec TFF=True --stage vectors
    python -I tools/scd_sweep.py seg.vec 2 1 --save declarees.npy
    qtgmc seg.y4m seg_luma.vec TFF=True ChromaMotion=False --stage vectors
    python -I tools/scd_sweep.py seg_luma.vec 2 1 --luma
    qtgmc seg.y4m a.y4m TFF=True --frames 300
    qtgmc seg.y4m b.y4m TFF=True ThSCD1=300 --frames 300
    python -I tools/pumping.py a.y4m b.y4m --declared declarees.npy

### La coupe que havsfunc a perdue

La détection dont on vient de parler est celle de MVTools : elle décide, vecteurs en
main, si deux images sont du même plan. QTGMC en avait une autre, plus simple, et
placée plus tôt. La moyenne de TR0, qui éteint le clignotement avant toute recherche,
mêle chaque image à ses voisines sans suivre le mouvement ; le script d'AviSynth
l'arrêtait quand la luma changeait de plus de 28 niveaux en moyenne. havsfunc r33 ne
l'arrête plus, par un argument mal passé dont l'histoire est dans `docs/ecarts.md`,
« La coupe ».

Pour voir ce que cela coûte, on a collé bout à bout deux scènes de synthèse un peu
bruitées, un panoramique puis des objets qui se croisent (720x576 en 4:2:2), et donné
la vidéo à havsfunc r33, tel quel puis l'argument corrigé. Comme on connaît la vérité,
on peut compter l'erreur : voici le PSNR de la luma, en dB, de la quatrième image avant
la coupe à la quatrième après.

| | -4 | -3 | -2 | -1 | +1 | +2 | +3 | +4 |
|---|---|---|---|---|---|---|---|---|
| Slower, r33 | 31,42 | 29,58 | 29,72 | 25,75 | 25,88 | 29,22 | 29,29 | 30,69 |
| Slower, corrigé | 31,33 | 28,85 | 30,84 | 28,86 | 28,58 | 30,31 | 28,42 | 30,62 |
| Faster, r33 | 30,66 | 30,65 | 29,27 | 25,74 | 25,85 | 28,79 | 29,88 | 29,87 |
| Faster, corrigé | 30,66 | 30,65 | 29,27 | 28,25 | 28,45 | 28,79 | 29,88 | 29,87 |
| Super Fast, r33 | 29,95 | 29,95 | 28,71 | 25,14 | 25,25 | 28,26 | 29,26 | 29,27 |
| Super Fast, corrigé | 29,95 | 29,95 | 27,54 | 26,56 | 25,25 | 28,26 | 29,26 | 29,27 |

En Slower et en Faster, sans la protection, les deux images qui encadrent la coupe sont
exactement celles de NNEDI3, à l'octet près. Le clip de recherche, où deux scènes se
mêlent, a donné des vecteurs si mauvais que MDegrain a écarté toutes les voisines : rien
de l'autre scène ne passe dans la sortie, mais rien ne la lisse non plus. Avec elle, les
voisines du même plan redeviennent utiles, et ces images gagnent 2,5 à 3 dB. Le gain
n'est pas sans contrepartie : en Slower, la troisième image de chaque côté perd un peu
moins d'un décibel. En Medium, rien ne change : ThSCD1 à 180 rejetait déjà toutes les
voisines dans ces scènes-là. Et si la coupe tombe entre les deux trames d'une même
image, Slower y gagne autant, Faster rien.

Sur la capture entière, l'image change d'un coup cinquante-sept fois : cinquante-deux
sauts nets d'une trame à la suivante, et cinq où une trame isolée ne ressemble ni à celle
d'avant ni à celle d'après. C'est un peu plus de cent images de sortie sur 70 852. (On a
mesuré l'écart moyen de luma entre les trames successives, doublées comme TR0 les reçoit ;
la médiane est de 7,7 niveaux, et 198 écarts dépassent 28.)

Mais ces 28 niveaux sont franchis aussi 125 fois en plein mouvement de caméra, là où la
protection s'arrêterait à tort. Sur `shake`, la scène de synthèse qui imite une caméra
tenue à la main, elle prend treize secousses pour des coupes et coûte 1,5 dB en Slower,
0,4 en Faster. L'option `--scene-cuts` du port, qui donne octet pour octet le havsfunc
corrigé de ce tableau, convient donc aux vidéos montées et posément filmées.
