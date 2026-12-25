"""L'anglais des schémas : la phrase française, telle que schemas.py l'écrit, et sa traduction.

Les mots sont ceux de docs/understanding.md et de docs/trials.md. Un texte qui sert à
plusieurs schémas n'est traduit qu'une fois, sous le premier.
"""

ANGLAIS = {
    # peigne
    "Le peigne de l'entrelacement": "The combing of interlaced video",
    "Un disque se déplace. La trame du haut le voit à un instant, la trame du bas un cinquantième de seconde plus tard, un "
    "peu plus loin. Réunies, elles montrent un disque aux bords en peigne ; quand il s'arrête, le peigne disparaît.":
        "A disc is moving. The top field sees it at one moment, the bottom field a fiftieth of a second later, a little "
        "further along. Put together, they show a disc whose edges look like a comb; when it stops, the comb disappears.",
    "Trame du haut": "Top field",
    "une ligne sur deux": "every other line",
    "Trame du bas": "Bottom field",
    "un cinquantième de seconde après": "a fiftieth of a second later",
    "Les deux réunies": "The two together",
    "le peigne, dès que cela bouge": "the comb, as soon as things move",
    # scintillement
    "Un trait d'une ligne clignote": "A stroke one line high flickers",
    "Un trait d'une seule ligne appartient à la trame du haut. Complétée seule, cette trame montre le trait ; la trame du "
    "bas, complétée seule, ne le montre pas. À l'écran, le trait apparaît et disparaît.":
        "A stroke that is a single line high belongs to the top field. Completed on its own, this field shows the stroke; "
        "the bottom field, completed on its own, does not. On the screen, the stroke appears and disappears.",
    "La scène": "The scene",
    "un trait d'une ligne": "a stroke one line high",
    "complétée seule": "completed on its own",
    "À l'écran": "On the screen",
    "tour à tour (ralenti)": "in turn (slowed down)",
    "Les repères de couleur marquent les lignes que la caméra a relevées ; les autres sont calculées.":
        "The coloured marks show the lines that the camera read; the others are computed.",
    # idee
    "L'idée de QTGMC": "The idea of QTGMC",
    "La ligne qui manque à l'image présente a été relevée un instant plus tôt par l'autre trame. L'objet a bougé depuis : il "
    "faut la reprendre là où elle était.":
        "The line that the present picture lacks was read a moment earlier by the other field. The object has moved since: "
        "the line must be taken back from where it was.",
    "Un instant plus tôt": "A moment earlier",
    "l'autre trame": "the other field",
    "Maintenant": "Now",
    "la trame présente": "the present field",
    "Cette ligne, la caméra l'a vue.": "This line, the camera saw it.",
    "Elle manque ici : on la reprend, à sa place d'alors.": "Missing here: we take it back from where it was.",
    # moyenne
    "La moyenne dans le temps éteint le clignotement": "Averaging in time puts out the flicker",
    "Le contraste d'un trait d'une ligne dans huit images successives : complété seul, il vaut 100 puis 0 ; moyenné, 50 "
    "partout ; ravivé et borné, 75 partout.":
        "The contrast of a stroke one line high in eight successive pictures: completed on its own, it is 100, then 0; "
        "averaged, 50 throughout; revived and bounded, 75 throughout.",
    "Chaque trame seule": "Each field on its own",
    "100, puis 0 : le trait clignote": "100, then 0: the stroke flickers",
    "Moyenne de cinq images": "Average of five pictures",
    "50 partout : stable, mais pâle": "50 throughout: steady, but pale",
    "Ravivée, puis bornée": "Revived, then bounded",
    "75 partout": "75 throughout",
    "image 1": "picture 1",
    "image 8": "picture 8",
    # quatre-lettres
    "Les quatre lettres de TGMC, dans l'ordre où elles travaillent": "The four letters of TGMC, in the order in which they work",
    "Cinq images qui se suivent, où un objet avance : T, le temps. Dans chacune, une flèche va de l'objet à la place qu'il "
    "occupe dans l'image du milieu : M, le mouvement. Chaque objet est ramené à cette place : C, la compensation. Les cinq "
    "images se mélangent enfin selon les poids 1, 4, 6, 4 et 1, qui dessinent une cloche : G, de Gauss.":
        "Five successive pictures, in which an object moves along: T, time. In each of them, an arrow goes from the object to "
        "the place it holds in the middle picture: M, motion. Each object is brought back to that place: C, compensation. The "
        "five pictures are finally mixed with the weights 1, 4, 6, 4 and 1, which draw a bell: G, for Gauss.",
    "le temps": "time",
    "cinq images qui se suivent": "five successive pictures",
    "le mouvement": "motion",
    "de combien il a bougé": "how far it has moved",
    "la compensation": "compensation",
    "chacun remis à sa place": "each put back in its place",
    "la cloche de Gauss": "the bell of Gauss",
    "la voix de chaque image": "the votes of each picture",
    "deux avant": "two before",
    "avant": "before",
    "maintenant": "now",
    "après": "after",
    "deux après": "two after",
    # chaine
    "Les deux voies de la chaîne": "The two lanes of the chain",
    "En haut, la voie qui cherche le mouvement : doubler les lignes, moyenner et flouter, chercher. En bas, la voie qui "
    "fabrique l'image : compléter par NNEDI3, moyenner le long du mouvement, raviver, borner, apaiser. Les vecteurs trouvés "
    "en haut servent en bas.":
        "At the top, the lane that looks for the motion: double the lines, average and blur, search. At the bottom, the lane "
        "that makes the picture: complete with NNEDI3, average along the motion, revive, bound, calm. The vectors found at the "
        "top are used at the bottom.",
    "Pour trouver le mouvement": "To find the motion",
    "ces images ne se verront jamais": "nobody will ever see these pictures",
    "Pour fabriquer l'image": "To make the picture",
    "chaque retouche se verra": "every retouch will show",
    "doubler": "double",
    "les lignes": "the lines",
    "moyenner,": "average,",
    "réparer, flouter": "repair, blur",
    "chercher": "look for",
    "compléter": "complete",
    "moyenner le": "average along",
    "long du mouv.": "the motion",
    "raviver": "revive",
    "borner": "bound",
    "apaiser": "calm",
    "trames": "fields",
    "images/s": "pictures/s",
    "vecteurs : d'où vient chaque carré": "vectors: where each square was",
    # pixels-nombres
    "Une image est un tableau de nombres": "A picture is a table of numbers",
    "À gauche, un morceau d'image agrandi : un trait clair sur fond sombre. À droite, le même morceau, avec le nombre que "
    "porte chaque pixel, de 0 pour le noir à 255 pour le blanc.":
        "On the left, an enlarged piece of a picture: a bright stroke on a dark background. On the right, the same piece, with "
        "the number that each pixel carries, from 0 for black to 255 for white.",
    "Ce que l'on voit": "What we see",
    "Ce que le programme lit": "What the program reads",
    # couleur
    "Partager la couleur entre pixels voisins": "Sharing colour between neighbouring pixels",
    "Trois façons de ranger la couleur. En 4:4:4 chaque pixel a la sienne ; en 4:2:2 deux pixels côte à côte partagent la "
    "même ; en 4:2:0 quatre pixels en carré.":
        "Three ways of storing colour. In 4:4:4 each pixel has its own; in 4:2:2 two pixels side by side share the same one; in "
        "4:2:0 four pixels in a square do.",
    "une couleur par pixel": "one colour per pixel",
    "4:2:2, la cassette": "4:2:2, the tape",
    "une couleur pour deux pixels": "one colour for two pixels",
    "4:2:0, le DVD": "4:2:0, the DVD",
    "une couleur pour quatre": "one colour for four",
    # flou
    "Un flou est une moyenne pesée": "A blur is a weighted average",
    "Une rangée de pixels vaut 10, sauf un, qui vaut 90. Chaque pixel du résultat est la moyenne de trois voisins, celui du "
    "milieu comptant double : le pic de 90 devient 30, 50, 30.":
        "A row of pixels is worth 10, except one, which is worth 90. Each pixel of the result is the average of three "
        "neighbours, the middle one counting double: the peak of 90 becomes 30, 50, 30.",
    "Avant": "Before",
    "Après": "After",
    "Le pixel du milieu :": "The pixel in the middle:",
    "Le pic s'étale et s'abaisse ;": "The peak spreads and sinks;",
    "le total, lui, ne change pas.": "the total does not change.",
    # cloche
    "Des moyennes de deux, répétées, dessinent la cloche de Gauss": "Averages of two, repeated, draw the bell of Gauss",
    "À gauche, le début du triangle de Pascal : 1 1, puis 1 2 1, 1 3 3 1 et 1 4 6 4 1, où chaque nombre est la somme des deux "
    "qui le surmontent. À droite, la dernière ligne en barres, et la courbe de Gauss qui la suit de près.":
        "On the left, the beginning of Pascal's triangle: 1 1, then 1 2 1, 1 3 3 1 and 1 4 6 4 1, where each number is the sum "
        "of the two above it. On the right, the last row drawn as bars, and the bell of Gauss, which follows it closely.",
    "Des moyennes de deux, répétées": "Averages of two, repeated",
    "chaque nombre est la somme des deux du dessus": "each number is the sum of the two above it",
    "Les poids de QTGMC": "The weights of QTGMC",
    "en trait, la cloche de Gauss": "the line is the bell of Gauss",
    # minimum-maximum
    "Le minimum, puis le maximum": "The minimum, then the maximum",
    "Un profil porte un pic étroit et un plateau large. Prendre le minimum de trois voisins efface le pic et rogne le "
    "plateau ; prendre ensuite le maximum rend au plateau sa largeur, mais le pic ne revient pas.":
        "A profile has a narrow peak and a wide plateau. Taking the minimum of three neighbours wipes out the peak and eats "
        "into the plateau; then taking the maximum gives the plateau back its width, but the peak does not return.",
    "Au départ": "To begin with",
    "un pic étroit, un plateau large": "a narrow peak, a wide plateau",
    "Le minimum de trois voisins": "The smallest of three",
    "le pic disparaît": "the peak disappears",
    "puis leur maximum": "then the largest",
    "le plateau revient, pas le pic": "the plateau returns, not the peak",
    # contretemps
    "À parts égales, le clignotement s'inverse ; avec les poids 1, 2, 1, il s'éteint":
        "In equal shares, the flicker is inverted; with the weights 1, 2, 1, it dies out",
    "Le contraste d'un trait d'une ligne dans huit images successives. Seul, il vaut 100 puis 0. La moyenne de trois images à "
    "parts égales donne 33 puis 67 : le trait clignote à contretemps. Avec les poids 1, 2, 1, elle donne 50 partout.":
        "The contrast of a stroke one line high in eight successive pictures. On its own, it is 100, then 0. The average of "
        "three pictures in equal shares gives 33, then 67: the stroke flickers the other way round. With the weights 1, 2, 1, "
        "it gives 50 throughout.",
    "Le trait, image par image": "The stroke, picture by picture",
    "100, puis 0 : il clignote": "100, then 0: it flickers",
    "Trois images à parts égales": "Three pictures, equal shares",
    "33, puis 67 : à contretemps": "33, then 67: the other way round",
    "Avec les poids 1, 2, 1": "With the weights 1, 2, 1",
    "50 partout : il ne clignote plus": "50 throughout: it no longer flickers",
    # interpolation
    "Deviner une ligne d'après quatre": "Guessing a line from four",
    "Quatre lignes connues valent 100, 120, 160 et 170. Une courbe lisse passe par ces quatre points ; à mi-chemin des deux "
    "du milieu, elle donne la valeur de la ligne manquante.":
        "Four known lines are worth 100, 120, 160 and 170. A smooth curve goes through these four points; halfway between the "
        "two in the middle, it gives the value of the missing line.",
    "Une colonne de l'image": "A column of the picture",
    "arrondi à 141": "rounded to 141",
    "ligne du dessus": "line above",
    "du dessous": "line below",
    # reparation
    "Trier les changements d'après leur hauteur": "Sorting the changes by their height",
    "Deux colonnes de pixels montrent ce que la moyenne a changé. Un changement haut d'une ligne disparaît quand on prend le "
    "plus petit de cinq voisins, et le plus grand de cinq ne le ramène pas ; un changement haut de sept lignes revient entier.":
        "Two columns of pixels show what the average has changed. A change one line high disappears when the smallest of five "
        "neighbours is taken, and the largest of five does not bring it back; a change seven lines high comes back whole.",
    "Un trait qui clignote": "A stroke that flickers",
    "le changement a une ligne de haut": "the change is one line high",
    "le changement": "the change",
    "plus petit de 5": "smallest of 5",
    "plus grand de 5": "largest of 5",
    "Rien ne reste : on garde la moyenne.": "Nothing is left: we keep the average.",
    "Une personne qui passe": "Someone walking past",
    "le changement a sept lignes de haut": "the change is seven lines high",
    "Tout revient : on rend l'image d'avant.": "All of it returns: we undo the average.",
    # ressemblance
    "Mesurer la ressemblance de deux carrés": "Measuring how alike two squares are",
    "Deux carrés de quatre pixels de côté, l'un de l'image présente, l'autre de l'image voisine. On fait la différence "
    "pixel par pixel, sans signe, et l'on additionne : plus la somme est petite, plus les carrés se ressemblent.":
        "Two squares, four pixels on a side, one from the present picture, the other from the neighbouring one. The difference "
        "is taken pixel by pixel, without its sign, and added up: the smaller the sum, the more alike the squares.",
    "Ici": "Here",
    "Là-bas": "There",
    "L'écart, sans signe": "The difference, without sign",
    "somme": "sum",
    "Zéro voudrait dire : les mêmes pixels, exactement.": "Zero would mean: the very same pixels.",
    # recherche
    "Chercher de proche en proche": "Searching from place to place",
    "Une carte des déplacements possibles, d'autant plus sombre que le carré ressemble. La recherche part d'une première "
    "idée, essaie six points en hexagone, va au meilleur, recommence, puis finit par les huit points voisins.":
        "A map of the possible displacements, darker where the square is more alike. The search starts from a first idea, tries "
        "six points in a hexagon, goes to the best, begins again, then ends with the eight neighbouring points.",
    "1. Partir d'une bonne idée": "1. Start from a good idea",
    "le mouvement des carrés voisins": "the motion of the neighbouring squares",
    "2. Essayer six points autour": "2. Try six points around it",
    "et marcher vers le meilleur": "and walk towards the best",
    "3. Recommencer": "3. Begin again",
    "tant que le centre n'est pas le meilleur": "until the centre is the best",
    "4. Finir par les huit voisins": "4. End with the eight neighbours",
    "le cadre vert est la réponse": "the green frame is the answer",
    "Chaque case est un déplacement possible ; plus elle est sombre, mieux le carré ressemble.":
        "Each cell is a possible displacement; the darker it is, the more alike the square.",
    "24 essais, au lieu de 120.": "24 trials, instead of 120.",
    # pyramide
    "Chercher d'abord dans une petite image": "Searching in a small picture first",
    "La même scène à quatre tailles, chacune moitié de la précédente. Un grand déplacement dans l'image entière n'est plus "
    "qu'un petit pas dans la plus petite ; la réponse, doublée d'étage en étage, sert de point de départ au suivant.":
        "The same scene at four sizes, each half the one before. A long displacement in the full picture is only a short step "
        "in the smallest; the answer, doubled from floor to floor, is the starting point for the next.",
    "122 pixels": "122 pixels",
    "61 pixels": "61 pixels",
    "30 pixels": "30 pixels",
    "Image entière": "Full picture",
    "puis moitié, quart, huitième...": "then half, quarter, eighth...",
    "On commence ici,": "We start here,",
    "où le pas est court,": "where the step is short,",
    "et l'on remonte.": "and climb back up.",
    # demi-pixel
    "Regarder entre deux pixels": "Looking between two pixels",
    "Pour connaître l'image à mi-chemin de deux pixels, on pèse les six pixels voisins par 1, -5, 20, 20, -5 et 1, et l'on "
    "divise par 32.":
        "To know the picture halfway between two pixels, the six neighbouring pixels are weighed by 1, -5, 20, 20, -5 and 1, and "
        "the sum is divided by 32.",
    "Six pixels voisins, et le point qu'on cherche entre les deux du milieu":
        "Six neighbouring pixels, and the point we want between the middle two",
    "La moyenne des deux pixels du milieu dirait 90, et raboterait la crête.":
        "The average of the middle two would say 90, and plane down the crest.",
    # reseau
    "NNEDI3 : deviner un pixel d'après ses voisins": "NNEDI3: guessing a pixel from its neighbours",
    "Le pixel manquant est entouré d'une fenêtre de seize colonnes sur six lignes connues. Trente-deux neurones regardent "
    "cette fenêtre ; chacun propose une valeur et dit combien il s'y fie ; la réponse est la moyenne de leurs avis.":
        "The missing pixel is surrounded by a window of sixteen columns on six known lines. Thirty-two neurons look at this "
        "window; each proposes a value and says how far it trusts it; the answer is the average of their opinions.",
    "La fenêtre": "The window",
    "16 colonnes, 6 lignes de la trame": "16 columns, 6 lines of the field",
    "32 neurones": "32 neurons",
    "un avis, et son poids": "an opinion, and its weight",
    "Le pixel": "The pixel",
    "moyenne des avis": "average opinion",
    "Les lignes blanches sont celles qui manquent ; la fenêtre est centrée sur le pixel à deviner.":
        "The white lines are the missing ones; the window is centred on the pixel to be guessed.",
    # compensation
    "Moyenner avec ou sans le mouvement": "Averaging with or without the motion",
    "Un objet occupe trois places dans trois images successives. Leur moyenne simple montre trois fantômes pâles ; si l'on "
    "ramène d'abord l'objet à la même place, la moyenne le montre net.":
        "An object holds three places in three successive pictures. Their plain average shows three pale ghosts; if the object "
        "is first brought back to the same place, the average shows it sharp.",
    "Trois images successives": "Three successive pictures",
    "l'objet avance": "the object moves along",
    "ici": "here",
    "Moyenne simple": "Plain average",
    "trois fantômes": "three ghosts",
    "Moyenne compensée": "Compensated average",
    "chaque image ramenée à sa place": "each picture put back in its place",
    # recouvrement
    "Des carrés qui se recouvrent": "Squares that overlap",
    "Chaque carré s'éteint doucement vers ses bords pendant que son voisin s'allume. En tout point la somme des poids vaut "
    "un : aucune couture ne se voit.":
        "Each square fades gently towards its edges while its neighbour comes up. At every point the sum of the weights is one: "
        "no seam shows.",
    "Le poids de chaque carré, le long d'une ligne": "The weight of each square, along a line",
    "leur somme : toujours 1": "their sum: always 1",
    "8 pixels séparent deux carrés voisins, larges de 16.": "Neighbouring squares, 16 pixels wide, stand 8 pixels apart.",
    # confiance
    "La confiance selon la ressemblance": "Trust according to likeness",
    "Le poids d'un carré voisin baisse à mesure que l'écart grandit : 1 pour un écart nul, 0,6 pour la moitié du seuil, 0 au "
    "seuil et au-delà.":
        "The weight of a neighbouring square falls as the difference grows: 1 for no difference, 0.6 for half the threshold, 0 "
        "at the threshold and beyond.",
    "Ce que pèse un carré voisin dans la moyenne": "What a neighbouring square weighs in the average",
    "identique : poids entier": "identical: full weight",
    "moitié du seuil : 0,6": "half the threshold: 0.6",
    "au seuil : plus rien": "at the threshold: none",
    "écart": "difference",
    "Seuil 640, celui de la première moyenne (ThSAD1).": "Threshold 640, that of the first average (ThSAD1).",
    # raviver
    "Raviver, puis retenir": "Revive, then hold back",
    "Le profil d'un contour. La moyenne l'a adouci ; le réaffûtage le redresse mais déborde de part et d'autre ; les bornes "
    "coupent ce qui dépasse.":
        "The profile of an outline. The average has softened it; the sharpening steepens it but overshoots on both sides; the "
        "bounds cut off what sticks out.",
    "Après la moyenne": "After the average",
    "le contour est mou": "the outline is soft",
    "Ravivé": "Revived",
    "plus raide, mais il déborde": "steeper, but it overshoots",
    "Borné": "Bounded",
    "raide, et sans liseré": "steep, and without a rim",
    "En pointillé, la plus petite et la plus grande valeur que la caméra ait vues là.":
        "Dotted, the smallest and the largest value that the camera saw there.",
    # ondes
    "Retirer le bruit onde par onde": "Removing noise wave by wave",
    "À gauche, une courbe tremblée par le bruit. Au milieu, la force de chacune des ondes qui la composent : trois sont fortes, "
    "les autres, faibles, viennent du bruit. À droite, la courbe refaite sans les plus faibles, presque lisse.":
        "On the left, a curve made shaky by noise. In the middle, the strength of each of the waves it is made of: three are "
        "strong, the others, weak, come from the noise. On the right, the curve made again without the weakest, almost smooth.",
    "Une courbe et son bruit": "A curve and its noise",
    "ce qu'on relève": "what is measured",
    "Les ondes qui la composent": "The waves it is made of",
    "des plus lentes aux plus rapides": "from the slowest to the fastest",
    "Sans le bruit": "Without the noise",
    "ce qu'on refait": "what is made again",
    "ce que donne le bruit": "what the noise gives",
    "On retire à chaque onde la part qui vient du bruit : les fortes n'en souffrent guère, les faibles disparaissent.":
        "Each wave loses the share that comes from the noise: the strong ones hardly suffer, the weak ones vanish.",
    # contour
    "Suivre un contour oblique": "Following a slanting outline",
    "Deux lignes connues portent le même bord, décalé de six pixels. Relier chaque pixel à celui d'en face, tout droit, donne au "
    "milieu une bande grise ; relier en oblique donne un bord net, à mi-chemin.":
        "Two known lines carry the same edge, shifted by six pixels. Joining each pixel to the one straight opposite gives a grey "
        "band in the middle; joining them on the slant gives a sharp edge, halfway.",
    "Tout droit": "Straight down",
    "le bord devient une bande grise": "the edge becomes a grey band",
    "Le long du contour": "Along the outline",
    "le bord reste net": "the edge stays sharp",
    "En haut et en bas, les lignes que la trame a relevées ; au milieu, dans le cadre, celle qu'on calcule.":
        "Above and below, the lines that the field read; in the middle, in the frame, the one we compute.",
    # paresse
    "On ne calcule que ce qu'on demande": "Only what is asked for is computed",
    "Cinq étages en file. La demande de l'image 7 remonte de la sortie vers l'entrée ; les résultats redescendent. Chaque "
    "étage garde ses dernières images, que la demande suivante retrouvera toutes faites.":
        "Five stages in a row. The request for picture 7 goes up from the output to the input; the results come back down. Each "
        "stage keeps its latest pictures, which the next request will find ready made.",
    "lire": "read",
    "images gardées": "pictures kept",
    "4 à 10": "4 to 10",
    "moyenner": "average",
    "6 à 8": "6 to 8",
    "« Donne-moi l'image 7 »": '"Give me picture 7"',
    "la demande part de la sortie et remonte ; l'image redescend": "the request starts from the output and goes up; the picture comes down",
    "Pour l'image 8, presque tout est déjà là : chaque étage n'a qu'une image neuve à faire.":
        "For picture 8, nearly everything is there already: each stage has only one new picture to make.",
    # tube
    "Un flux qui ne repasse pas": "A stream that does not come back",
    "ffmpeg lit la cassette, qtgmc la désentrelace, ffmpeg l'enregistre : trois programmes reliés par des tubes. qtgmc ne garde "
    "en mémoire qu'une fenêtre d'images autour de celle qu'il calcule.":
        "ffmpeg reads the tape, qtgmc deinterlaces it, ffmpeg records it: three programs joined by pipes. qtgmc keeps in memory "
        "only a window of pictures around the one it is computing.",
    "ffmpeg": "ffmpeg",
    "lit la vidéo": "reads the video",
    "qtgmc": "qtgmc",
    "désentrelace": "deinterlaces",
    "enregistre": "records",
    "tube": "pipe",
    "La vidéo, image après image": "The video, picture after picture",
    "En bleu pâle, les images gardées en mémoire ; en bleu, celle qu'on calcule.":
        "In pale blue, the pictures kept in memory; in blue, the one being computed.",
    "La cassette dure des heures ; la fenêtre, elle, ne grandit pas.": "The tape lasts for hours; the window does not grow.",
    # vectoriel
    "Un calcul à la fois, ou trente-deux": "One computation at a time, or thirty-two",
    "En haut, une instruction ordinaire traite un pixel, puis le suivant. En bas, une instruction vectorielle en traite "
    "trente-deux d'un coup.":
        "At the top, an ordinary instruction deals with one pixel, then the next. At the bottom, a vector instruction deals with "
        "thirty-two of them at a stroke.",
    "Un pixel par instruction": "One pixel per instruction",
    "trente-deux instructions": "thirty-two instructions",
    "Trente-deux pixels par instruction": "Thirty-two pixels per instruction",
    "une seule": "only one",
    "Le même travail, dans un registre de 32 octets ; mais tous les pixels doivent subir la même opération.":
        "The same work, in a register of 32 bytes; but every pixel must undergo the same operation.",
    # dents
    "La même erreur : des dents, ou un léger flou": "The same mistake: teeth, or a slight blur",
    "Un trait oblique sur fond clair. Les vecteurs se trompent d'un pixel. À qui garde les lignes relevées et va chercher les "
    "autres à côté, l'erreur donne un trait dentelé, juste une ligne sur deux. À qui moyenne toutes les lignes, elle donne un "
    "trait un peu flou, sans dents.":
        "A slanting stroke on a light background. The vectors are wrong by one pixel. To whoever keeps the lines that were read "
        "and fetches the others from the side, the mistake gives a jagged stroke, right on every other line. To whoever averages "
        "all the lines, it gives a stroke a little blurred, without teeth.",
    "un trait fin, de biais": "a thin stroke, on the slant",
    "Lignes relevées gardées": "Keeping the lines read",
    "juste, faux, juste, faux : des dents": "right, wrong, right, wrong: teeth",
    "Tout moyenné": "Averaging everything",
    "la même erreur : un léger flou": "the same mistake: a slight blur",
    "Dans les deux cas, les vecteurs se trompent d'un pixel. En bleu, les lignes relevées ; en orange, celles qu'on va chercher.":
        "In both cases, the vectors are wrong by one pixel. In blue, the lines that were read; in orange, those we fetch.",
}
