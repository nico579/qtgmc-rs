# Le port sur ARM

Les Mac récents, comme les téléphones, ont un processeur ARM, qui ne comprend pas les
instructions d'Intel. Le programme s'y compile pourtant sans rien changer, parce que chaque
calcul existe aussi en Rust ordinaire ; il y rendait les bons octets dès le premier essai. Il
était seulement trois fois plus lent qu'il ne pouvait l'être. On raconte ici comment il a reçu
des noyaux en NEON, les instructions vectorielles d'ARM, ce que chacun a rapporté, et comment
ils vivent à côté de ceux d'Intel.

En bref : les octets sont ceux du PC, et avec les réglages conseillés le Mac rend près de 1 400
images par seconde, contre 353 avant ces noyaux et 86 sur le PC. Les deux machines n'ont rien de
comparable. Le Mac a un Apple M5 Pro, de 6 cœurs rapides et 12 autres, et 48 Go (macOS 27.2.1,
Rust 1.100.0) ; le PC, un Core i3-8130U de 2 cœurs et 4 fils.

## L'idée est commune, l'arithmétique ne l'est pas

Prenons la moyenne pondérée de MDegrain : un bloc de l'image, et un bloc dans chacune de ses
voisines, chacun avec son poids, 256 en tout. Intel offre `pmaddubsw`, qui multiplie
trente-deux octets par autant de poids et ajoute les produits deux à deux ; mais un poids n'y
dépasse pas 127, et le bloc de l'image en pèse souvent davantage. Il faut donc le partager
entre les autres, pour former des couples équilibrés. ARM offre `umlal`, qui ajoute à un mot de
16 bits le produit de deux octets sans signe. Le bloc de l'image n'y est qu'un bloc comme les
autres, et il n'y a rien à partager.

Voilà ce qui sépare les deux processeurs, et c'est peu de lignes. Presque tout le reste leur
est commun : composer l'image par bandes, savoir quelles tailles de bloc s'y prêtent, préparer
les adresses et les poids, ranger les lignes finies, et surtout vérifier que le résultat est
juste. La disposition des fichiers en découle. Chaque étage a un fichier commun, qui porte
l'idée, les conditions d'emploi, la conduite du calcul et les essais ; dans le dossier du même
nom, un fichier par processeur ne contient que ses noyaux.

| Étage | Fichier commun | Intel | ARM |
|---|---|---|---|
| Recherche du mouvement, par rangées | `mvtools/search/rows.rs` | `avx2.rs` | `neon.rs` |
| Ressemblance de deux blocs (SAD, SATD) | `mvtools/sad.rs` | `x86.rs` | `neon.rs` |
| MDegrain et MCompensate, par bandes | `mvtools/strips.rs` | `avx2.rs` | `neon.rs` |
| Les mêmes, bloc par bloc | `mvtools/overlap.rs` | `x86.rs` | `neon.rs` |
| Demi-pixel de MSuper | `mvtools/wiener.rs` | `avx2.rs` | `neon.rs` |
| NNEDI3 | `nnedi3/screen.rs` et `nnedi3/predict.rs` | `nnedi3/avx2.rs` | `nnedi3/neon.rs` |
| Chemin d'EEDI3 | `eedi3/path.rs` | le code commun, compilé pour AVX2 | `eedi3/neon.rs` |
| Flou gaussien | `fmtc/gauss/cascade.rs` | `x86.rs` | `neon.rs` |
| KOBSF | `vs/kobsf/cascade.rs` | `avx2.rs` | `neon.rs` |
| Merge | `vs/blend.rs` | `avx2.rs` | `neon.rs` |
| Convolution | `vs/around.rs` | `avx2.rs` | `neon.rs` |
| Petits étages fusionnés | `fused.rs` | `avx2.rs` | `neon.rs` |
| Outils de ces noyaux | `simd.rs` | `avx2.rs` | `neon.rs` |

Un fichier s'appelle `x86.rs`, et non `avx2.rs`, quand il contient aussi une version SSE2, le
socle de tout processeur Intel de 64 bits. Le fichier commun appelle ses noyaux sous un seul
nom, `kernels`, qui désigne les uns ou les autres selon le processeur pour lequel on compile.
Sur Intel, un second choix se fait à l'exécution, puisque certains processeurs n'ont pas AVX2 ;
sur ARM il n'y en a pas, car NEON fait partie de tout processeur de 64 bits.

Les essais y ont gagné. Chacun des deux jumeaux avait les siens, qui ne posaient pas les mêmes
questions ; réunis, ils les posent toutes aux deux.

## Comment on sait que c'est juste

Sur le Mac, le code de départ a rendu les octets du PC, 388 rendus sur 388, et le code muni de
ses noyaux aussi. Pour éprouver les essais eux-mêmes, on a introduit dans les noyaux 278
fautes, une à une : 264 ont été vues, et les quatorze autres ne changent aucun résultat
possible.

Sur le PC, il fallait pouvoir toucher à ces noyaux sans Mac. Un PC ne les exécute pas ; on l'a
donc fait par un détour. Les 190 instructions NEON qu'ils emploient ont été récrites en Rust
ordinaire, et les noyaux tournent, lentement, sur ce modèle. Encore faut-il que le modèle dise
vrai : le code tel qu'il est revenu du Mac y passe ses 136 essais, comme sur le Mac. Le code
réuni les passe aussi, et le programme entier, mis sur ce modèle, refait les 388 rendus sans
un octet de différence. Puis on a comparé les programmes eux-mêmes. Un PC sait très bien
écrire le code machine d'un ARM, à défaut de l'exécuter. Des 164 fonctions vectorielles de la
bibliothèque, 146 sont restées identiques, instruction pour instruction, après la réunion ;
dans les autres, aucune des boucles qui parcourent les pixels ne s'est allongée. (Le modèle
n'est pas dans le dépôt. L'outil ordinaire serait l'émulateur QEMU, qui exécute sur un PC un
programme écrit pour ARM.)

Pour Intel, la réunion ne devait rien changer, et elle n'a rien changé. Les 388 rendus y sont
les mêmes, à l'octet près. Des 467 fonctions vectorielles, 428 sont identiques, instruction pour
instruction. Et sur une machine au repos, en passes alternées, le même calcul demande le même
temps qu'avant, à 1 % près.

Restait ce que seul un Mac peut dire. Le programme réuni y est donc retourné : ses 139 essais y
passent, les 388 rendus y sont ceux du PC, à l'octet près, et il va aussi vite qu'avant la
réunion. Seule la comparaison avec VapourSynth n'a pas été faite sur un Mac.

## Vitesses, avant et après

Mesures prises sur secteur, programmes fermés, une version après l'autre, par un même script.
Images par seconde avec les 18 fils, dont 16 seulement avaient alors du travail (on verra plus loin
pourquoi) :

| Réglages | Départ | Optimisé | Gain | PC |
|---|---|---|---|---|
| Slower | 276 | 775 | x 2,8 | 63 |
| Slower ThSCD1=300 | 270 | 760 | x 2,8 | 62 |
| Slower ChromaMotion=False | 360 | 1 074 | x 3,0 | 88 |
| **Slower ThSCD1=300 ChromaMotion=False** (conseillé) | 353 | 1 071 | x 3,0 | 86 |
| Slow | 520 | 1 399 | x 2,7 | 113 |
| Medium | 614 | 1 798 | x 2,9 | 146 |
| Fast | 768 | 2 252 | x 2,9 | 172 |
| Faster | 1 007 | 2 767 | x 2,7 | 204 |
| Very Fast | 1 422 | 2 963 | x 2,1 | 200 |
| Super Fast | 1 703 | 3 138 | x 1,8 | 229 |
| Ultra Fast | 1 686 | 3 129 | x 1,9 | 228 |
| Ultra Fast SrchClipPP=2 | 1 635 | 3 373 | x 2,1 | 273 |
| Draft | 5 952 | 10 020 | x 1,7 | 720 |
| Slower SourceMatch=3 Lossless=2 | 93 | 256 | x 2,7 | 26 |
| Slower EdiMode=EEDI3 | 179 | 569 | x 3,2 | 29 |

Réglages conseillés, selon le nombre de fils :

| Fils | Départ | Optimisé |
|---|---|---|
| 1 | 35 | 111 |
| 2 | 59 | 162 |
| 4 | 131 | 396 |
| 6 | 176 | 529 |
| 18 | 360 | 1 176 |

La même ligne a donné 1 071, 1 047 puis 1 176 images par seconde au cours d'une même
mesure : un écart d'une dizaine de pour cent entre deux lignes ne dit rien.

Sur un fil, une image demande 11,5 ms de calcul au lieu de 31,3 (26,8 sur le PC). La
chaîne entière, du MJPEG au FFV1, passe de 233 à 516 images par seconde : ffmpeg y pèse
désormais plus que le port.

### Après la réunion

Le second passage a comparé, en les alternant, le programme optimisé sur le Mac et le programme
réuni. Le Mac tournait cette fois sur sa batterie. Images par seconde :

| Réglages | 18 fils, avant | 18 fils, réuni | 1 fil, avant | 1 fil, réuni |
|---|---|---|---|---|
| Slower ThSCD1=300 ChromaMotion=False | 1 207 | 1 208 | 111,5 | 112,5 |
| Slower | 812 | 804 | 86,6 | 86,9 |
| Placebo | 250 | 250 | 32,4 | 32,7 |
| Fast | 2 469 | 2 394 | 220 | 221 |
| Very Fast | 3 272 | 3 198 | 310 | 312 |
| Super Fast | 3 394 | 3 332 | 313 | 322 |
| Draft | 10 164 | 10 159 | 1 000 | 1 124 |
| Slower SourceMatch=3 Lossless=2 | 294 | 296 | 48,8 | 49,3 |
| Slower EdiMode=EEDI3 | 629 | 618 | 64,9 | 65,8 |

L'écart va de -3,0 à +0,7 % avec tous les fils, et de +0,4 à +3,1 % avec un seul, Draft mis à
part : cent de ses images ne demandent qu'un dixième de seconde, trop peu pour bien mesurer.
Noyau par noyau, les temps n'ont pas bougé, sauf celui de NNEDI3, plus court de 2 %.

### Combien d'images à la fois

Le port calculait deux images par fil, mais 16 au plus : moins que les 18 fils de ce Mac, dont
deux restaient sans travail. Images par seconde selon ce nombre, au premier passage :

| Réglages | 16 | 24 | 32 |
|---|---|---|---|
| conseillés (deux séries) | 1 106 et 1 145 | 1 230 et 1 275 | 1 233 et 1 274 |
| Placebo | 259 | 290 | 287 |
| Very Slow | 325 | 352 | 333 |
| Slower | 744 | 788 | 769 |
| Slower SourceMatch=3 Lossless=2 | 254 | 298 | 299 |
| Fast | 2 355 | 2 584 | 2 556 |
| Draft | 10 457 | 11 314 | 11 436 |

À 48, le débit s'effondre : 74 images par seconde, pour six fois plus de calcul. C'est que chaque
étape gardait ses 24 derniers résultats, et qu'elle les avait oubliés quand on les lui redemandait
de trop loin : tout se refaisait. Fallait-il alors en garder davantage ? Le second passage l'a
essayé. Le premier nombre dit combien d'images se calculent à la fois, le second combien de
résultats garde chaque étape :

| Réglages | 16 et 24 | 24 et 24 | 24 et 36 | 32 et 48 | 40 et 60 | 54 et 80 |
|---|---|---|---|---|---|---|
| conseillés | 1 260 | 1 387 | 1 381 | 1 368 | 1 562 | 1 351 |
| Slower | 757 | 847 | 832 | 840 | 884 | 807 |
| Fast | 2 232 | 2 428 | 2 425 | 2 476 | 2 636 | 2 365 |
| Draft | 9 925 | 11 064 | 10 982 | 10 996 | 10 740 | 10 108 |
| Slower SourceMatch=3 Lossless=2 | 281 | 319 | 312 | 323 | 486 | 462 |
| mémoire, réglages conseillés | 647 Mo | 667 Mo | 947 Mo | 1 226 Mo | 1 522 Mo | 2 043 Mo |

Vingt-quatre images au lieu de seize valent 9 à 14 % de vitesse, presque toujours sans mémoire de
plus (SourceMatch=3 en prend un quart de plus), et garder plus de résultats n'y ajoute rien. Le
programme calcule donc à présent deux images par fil, 24 au plus. Sur une machine de 8 fils ou
moins, rien ne change. (Ces deux tableaux sont d'avant la 0.6.0. Une étape n'y compte plus ses
résultats : elle garde chacun
[jusqu'à son dernier usage](pipeline-qtgmc.md#ce-que-garde-chaque-étape).)

La colonne « 40 et 60 » intrigue, car elle gagne encore. Le nombre d'images y dépasse deux fois
celui des fils : chaque fil en prend alors deux de suite, et réemploie pour la seconde ce qu'il
vient de calculer pour la première. Mais il y faut deux fois plus de mémoire, et l'on s'en est
tenu là.

## Ce que chaque noyau a rapporté

Un seul fil. Le banc `examples/kernels_bench.rs` donne, en ms pour 12 images 688x560 en
4:2:2 :

| Noyau | Fichier | Départ | NEON |
|---|---|---|---|
| NNEDI3 | `nnedi3/neon.rs` | 95,7 | 62,5 |
| MAnalyse | `mvtools/search/rows/neon.rs`, `mvtools/sad/neon.rs` | 63,5 | 14,0 |
| MAnalyse, écart 2 | les mêmes | 54,5 | 12,4 |
| MDegrain1 | `mvtools/strips/neon.rs` | 19,5 | 3,3 |
| MCompensate | le même | 3,0 | 1,3 |
| Flou gaussien | `fmtc/gauss/cascade/neon.rs` | 5,1 | 1,8 |

Sur une image de synthèse de même taille, en microsecondes :

| Étage | Fichier | Départ | NEON |
|---|---|---|---|
| EEDI3, mdis 8 (Slower) | `eedi3/neon.rs` | 17 600 | 7 100 |
| EEDI3, mdis 20 (greffon) | le même | 33 500 | 13 600 |
| KOBSF, rep 4 | `vs/kobsf/cascade/neon.rs` | 446 | 235 |
| KOBSF, rep 3 | le même | 317 | 119 |
| binomial0 | `fused/neon.rs` | 346 | 80 |
| Clip de recherche | le même | 571 | 58 |
| Réaffûtage | le même | 454 | 194 |
| binomial1 | le même | 118 | 42 |
| Limite temporelle | le même | 239 | 36 |
| Merge | `vs/blend/neon.rs` | 59 | 25 |
| Convolution 1-2-1 | `vs/around/neon.rs` | 92 | 66 |
| MDegrain1, blocs de 32 recouverts de 8 | `mvtools/overlap/neon.rs` | 316 | 115 |
| MCompensate, mêmes blocs | le même | 135 | 103 |
| MSuper, pel 2 | `mvtools/wiener/neon.rs` | 222 | 187 |

## Les détours de LLVM

À connaître avant de retoucher ces noyaux : LLVM réécrit les fonctions NEON à sa façon.

- `map` sur un tableau de registres peut rester un vrai appel de fonction, par la
  mémoire. Dans une boucle chaude, écrire les éléments un à un.
- Il sort de la boucle la moitié haute d'un registre constant, et perd alors `umlal2`. Il
  sépare aussi un arrondi qui devait se fondre dans un produit. `mvtools/strips/neon.rs` y
  répond par deux petites fonctions en `asm!`, `umlal2` et `opaque`.
- `opaque` n'a rien rapporté dans `mvtools/overlap/neon.rs` : elle n'y est pas.
- Il relit en mémoire, à chaque ligne, une adresse rangée dans une structure, s'il ne peut
  pas prouver que l'écriture en sortie ne la modifie pas. `mvtools/strips/neon.rs` copie
  donc ses adresses une fois par tuile : avec six images voisines, la boucle passe de 163
  instructions à 147.
- La division d'ARM en simple précision ne redonne pas la table de `rcpps` : une entrée
  sur 2 048 diffère. `simd/neon.rs` la corrige par un numérateur juste sous 1.

## Ce qui n'a rien donné

- NNEDI3 : trier par tranches de 64 pixels, évaluer trois pixels à la fois, relire les
  poids par `ld1r`, répartir autrement les registres. Le grand produit fait 70 % de
  l'étage, à 8 % du plancher que fixent les quatre unités de calcul.
- dfttest : une boucle de Wiener en NEON ne gagne que 3 %. Retirée.
- Demi-pixel de MSuper : forcer le filtre à 12 instructions au lieu de 14 gagnait 0,5 %
  du total, au prix d'une ruse illisible.

## Ce qui reste

- **dfttest** prenait 47 des 61 ms par image de `EZDenoise=2.0 Denoiser=dfttest`, une colonne
  à la fois. Ses blocs passent désormais quatre de front (`src/simd/lanes.rs`). Sur les machines
  de GitHub, un film ainsi débruité va 2,4 fois plus vite avec un processeur ARM de serveur, et
  de 2,3 à 3,6 fois plus vite sur un Mac à puce Apple.
- **NNEDI3** : 43 % du calcul aux réglages conseillés. Seule l'unité matricielle de la
  puce (SME) pourrait changer l'ordre de grandeur. Non essayé : les cœurs se la
  partagent, il faudrait de l'assembleur et une version NEON de repli.
- **Petits restes sans noyau** : `havs::bob` (0,2 ms par image, un cinquième de Draft),
  le redimensionnement de `zimg.rs` (0,3 ms en Super Fast et Ultra Fast), l'interpolation
  finale d'EEDI3, FFT3DFilter.
- **Plus de 8 bits par composante** : le parcours des chemins d'EEDI3 ne sait lire que des octets en
  NEON ; au-delà, c'est le code commun qui travaille. Et aucun Mac n'a encore mesuré les autres
  noyaux sur des mots de 16 bits.
- **EEDI3 sur Intel** : le noyau du Mac gardait les pixels sur 8 bits et leurs sommes sur 16.
  Le code commun, qui comptait en 32, a repris l'idée, et le PC y a gagné un cinquième. Il
  reste au Mac son parcours des chemins, où les meilleurs coûts ne quittent pas les registres :
  il s'écrirait aussi en AVX2.
