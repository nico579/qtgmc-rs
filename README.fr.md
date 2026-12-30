*[English](README.md) | **Français***

# qtgmc

Une cassette, un caméscope, un DVD : leurs vidéos sont **entrelacées**. Chaque image y mêle
deux instants, une ligne sur deux, et sur les écrans d'aujourd'hui tout ce qui bouge se
hérisse de dents. QTGMC sépare ces deux instants et rend à chacun son image entière, sans
peigne ni scintillement. Depuis 2010, c'est l'outil de ceux qui restaurent leurs vidéos avec
soin.

Didée en a trouvé la méthode, -Vit- en a fait QTGMC pour AviSynth, et HolyWu l'a transposé
pour VapourSynth dans havsfunc. Il fallait jusqu'ici installer l'un de ces deux ateliers, une
demi-douzaine de greffons et un script. Voici le même outil en un seul programme, récrit en
Rust, pour Windows, Linux et macOS : un fichier à poser à côté de ffmpeg, et les images de
havsfunc r33 à l'octet près. C'est aussi un greffon, pour [les logiciels de montage, AviSynth+ et
VapourSynth](#dans-votre-logiciel-de-montage-avisynth-ou-vapoursynth).

![Le peigne : une ligne sur deux montre l'objet à un autre instant](docs/img/peigne.svg)

**Le [guide](docs/comprendre.md) part de zéro et explique tout, avec des schémas** : ce qu'est
une trame, pourquoi une vidéo mal désentrelacée scintille, et ce que fait chaque étape pour
l'éviter.

## Pourquoi lui plutôt qu'AviSynth ou VapourSynth ?

QTGMC est un script : il fait travailler ensemble les greffons des autres. Sur un ordinateur
neuf, il faut donc commencer par monter l'atelier. Pour AviSynth, ce sont AviSynth+, quatre
greffons (MaskTools2, MVTools2, nnedi3, RgTools), deux scripts, et de quoi ouvrir la vidéo ;
pour VapourSynth, Python, VapourSynth, cinq greffons, trois modules et, là encore, de quoi
ouvrir la vidéo. Chaque pièce a sa version, il faut qu'elles s'entendent, et il reste ensuite à
écrire son propre script.

**Ici, tout est dans un seul fichier, et il n'y a rien à installer.** Il pèse une vingtaine de
mégaoctets et ne demande à côté de lui que ffmpeg, qu'il appelle lui-même pour ouvrir la vidéo et
enregistrer le résultat, son compris. On le pose dans un dossier, sans être administrateur de la
machine ; on l'efface quand on n'en veut plus. Une courte commande suffit, pour une vidéo comme
pour cent. Il commence aussitôt, quand la plupart des greffons qui ouvrent les vidéos lisent
d'abord le fichier entier pour en dresser l'index, et il partage lui-même le travail entre les
cœurs du processeur.

**Ce sont pourtant les mêmes images :** celles de havsfunc au pixel près, et celles du script
d'origine, sous AviSynth, à un niveau sur 255 près en moyenne,
[sans que les unes soient plus fidèles que les autres](docs/ecarts.md#loriginal-exécuté). Ce sont
aussi les mêmes 89 réglages, sous les mêmes noms : ce qu'on a écrit sur QTGMC depuis 2010 sert
toujours.

**Et elles le resteront.** Un atelier vit, et ses pièces changent. havsfunc
[a retiré QTGMC](https://github.com/HomeOfVapourSynthEvolution/havsfunc/releases/tag/r34) en
novembre 2025, au profit d'une réécriture, dans vs-jetpack, qui a ses propres réglages et rend une
autre image. Depuis [sa version R80](https://github.com/vapoursynth/vapoursynth/blob/master/ChangeLog),
de septembre 2026, VapourSynth ne charge plus les greffons faits pour son ancienne interface. Ce
fichier-ci ne dépend ni de l'un ni de l'autre, et donnera dans dix ans ce qu'il donne aujourd'hui.

**Il va plus vite que l'un et l'autre.** Voici combien d'images chacun rend par seconde, avec les
réglages ordinaires, d'une vidéo de 704 pixels sur 576. Le petit portable est de 2018 (Intel
i3-8130U, deux cœurs), la station de travail de 2017 (Xeon E3-1505M v6, quatre cœurs) :

| | Petit portable | Station de travail |
|---|---|---|
| **qtgmc** | **51** | **127** |
| vs-jetpack, sous VapourSynth | 36 | 88 |
| havsfunc, sous VapourSynth | 29 | 65 |
| QTGMC sous AviSynth+ | 30 | 56 |

`Preset=Faster` va trois fois plus vite, et qtgmc y reste en tête, comme sur les vidéos de 10 et de
16 bits. La [mesure](docs/verification.md#la-vitesse) porte sur un extrait public, et chacun peut la
refaire.

**Il sait aussi partager le travail avec la carte graphique**, et les images restent les mêmes, à
l'octet près. Ajoutez `opencl=True` : même la puce modeste du petit portable le fait aller un tiers
plus vite. C'est sans compter l'encodage ; pour un mp4, [elle peut s'en charger
aussi](#un-mp4-deux-fois-plus-vite). Une carte plus grosse n'apporte pas davantage : la Quadro P4000
de la station de travail ne lui fait gagner qu'un sixième, car plus de la moitié du travail reste au
processeur. Avant de lui confier le film, le programme fait passer un examen à la carte : elle doit
rendre les pixels du processeur, et assez vite pour l'aider. Sinon il s'en passe, et le dit. [Une
page](docs/carte-graphique.md) raconte ce qu'on lui confie, comment on sait qu'elle le fait bien, et
ce qui la retient. Nous avons essayé deux puces d'Intel et une carte de NVIDIA. Elle n'a sa part que
dans les vidéos de 8 bits, celles des cassettes, des caméscopes et des DVD.

**Il dit ce qu'il fait.** Un réglage inconnu, une vidéo qu'il ne sait pas lire, un ordre des
trames qui manque : il s'arrête, et une phrase explique quoi changer. Le [guide](docs/comprendre.md)
raconte chaque étape à qui n'y connaît rien, et [une page](docs/ecarts.md) recense tout ce qui
manque au port, ou qu'il fait autrement.

Si QTGMC n'est qu'une étape d'une restauration plus longue, faite d'autres filtres, qu'on règle en
regardant l'image dans une fenêtre d'aperçu, restez dans AviSynth ou VapourSynth : qtgmc [y va
aussi](#dans-votre-logiciel-de-montage-avisynth-ou-vapoursynth). Gardez le script d'origine si votre
installation marche et vous suffit. Si vous préférez les boutons aux commandes,
[StaxRip](https://github.com/staxrip/staxrip), sous Windows, et
[VapourBox](https://github.com/StuartCameronCode/VapourBox), sous Windows, macOS et Linux, font
tourner QTGMC pour vous. Et si vous avez une puissante carte graphique, et voulez tout lui confier,
quitte à ne pas avoir exactement les images de QTGMC, voyez les encodeurs de rigaya,
[NVEncC](https://github.com/rigaya/NVEnc) pour Nvidia,
[QSVEncC](https://github.com/rigaya/QSVEnc) pour Intel et
[VCEEncC](https://github.com/rigaya/VCEEnc) pour AMD : ils lisent la vidéo, la désentrelacent et
l'enregistrent eux-mêmes, et leur filtre `--vpp-rtgmc`, depuis le printemps 2026, refait QTGMC à sa
manière, assoupli pour la carte.

## Installer

Sur un Mac à puce Apple et sous Linux, [Homebrew](https://brew.sh) installe qtgmc et ffmpeg en une
commande :

```
brew install nico579/tap/qtgmc
```

Partout ailleurs, prenez l'archive de votre système :

| Système | Archive, dans les [releases](../../releases) | Une fois décompressée |
|---|---|---|
| Windows 10 ou 11 | `qtgmc-windows-x86_64.zip` | rien d'autre |
| Linux, PC | `qtgmc-linux-x86_64.tar.gz` | rien d'autre |
| Linux, ARM | `qtgmc-linux-arm64.tar.gz` | rien d'autre |
| macOS, puce Apple | `qtgmc-macos-arm64.zip` | `xattr -d com.apple.quarantine qtgmc` |
| macOS, puce Intel | `qtgmc-macos-x86_64.zip` | `xattr -d com.apple.quarantine qtgmc` |

Rangez `qtgmc` dans un dossier du `PATH`, et ouvrez un terminal dans celui de vos vidéos.

Il vous faut aussi [ffmpeg](https://ffmpeg.org/download.html). qtgmc ne le contient pas, mais
l'appelle de lui-même, pour ouvrir vos vidéos et pour enregistrer le résultat. Une commande
l'installe : `winget install ffmpeg` sous Windows, `brew install ffmpeg` sous macOS,
`sudo apt install ffmpeg` sous Debian et Ubuntu. Ou bien posez-le simplement dans le même dossier
que qtgmc. Toute version depuis la 4.4, de 2021, convient.

Sous macOS, le système refuse les programmes téléchargés qu'il ne connaît pas, et la commande du
tableau lève ce refus. Sous Linux, une distribution de 2019 ou plus récente convient.

Dans un logiciel de montage, VirtualDub, AviSynth+ ou VapourSynth, c'est [le
greffon](#dans-votre-logiciel-de-montage-avisynth-ou-vapoursynth) qu'il vous faut.

## Exemples

### Une vidéo, du début à la fin

```
qtgmc video.mpg video-50p.mp4
```

ffmpeg ouvre la vidéo, qtgmc la désentrelace, et ffmpeg enregistre le résultat avec le son de
l'original, en H.264 et en AAC, que lisent tous les appareils. La sortie a deux fois plus d'images,
50 par seconde au lieu de 25, ou 59,94 au lieu de 29,97 : chacun des deux instants a la sienne, et
le mouvement redevient fluide.

Si qtgmc s'arrête et réclame `TFF`, c'est que la vidéo ne dit pas laquelle de ses deux trames est
venue la première. Ajoutez `TFF=True` ; si ce qui bouge tremble alors d'avant en arrière, c'était
`TFF=False`. Et si vous ne savez même pas que la vidéo est entrelacée, ffmpeg compte, dans ses
dernières lignes, les images de chaque sorte, `TFF`, `BFF` (c'est `TFF=False`) ou `Progressive` :

```
ffmpeg -i video.mpg -vf idet -an -f null -
```

Tous les réglages s'ajoutent de la même façon, à la suite. Ce sont ceux de QTGMC, sous leurs
noms : ce qu'un script appelle `QTGMC(Preset="Slow", EZDenoise=2.0)` s'écrit ici
`Preset=Slow EZDenoise=2.0`.

### Selon la vidéo

**Une cassette VHS numérisée**, qu'on veut archiver sans rien perdre :

```
qtgmc vhs.avi vhs-50p.mkv TFF=True ThSCD1=300 ChromaMotion=False --vf "crop=688:560:16:8,setsar=12/11" -- -c:v ffv1 -level 3 -g 1 -slicecrc 1 -c:a copy
```

`ThSCD1=300 ChromaMotion=False` tient compte du grain de la bande, qui sans cela fait croire à un
changement de scène, et l'image se met à alterner entre le net et le mou. `--vf` fait préparer
l'image par ffmpeg avant que qtgmc ne la voie : `crop` ôte les bords instables de la bande (la
largeur, la hauteur, puis ce qu'on retire à gauche et en haut, toujours par multiples de 4), et
`setsar` donne la forme des pixels, que beaucoup de captures ne disent pas : 12/11 en Europe, 10/11
en Amérique.

Ce qui suit `--` dit à ffmpeg comment enregistrer le résultat, à la place de ce qu'il fait sans
cela, et qui est `-c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac`. Ici, FFV1 enregistre l'image sans
perte, et `-c:a copy` prend le son tel quel ; on en tirera plus tard des copies à regarder.

**Un caméscope DV ou un DVD** ne demandent rien de plus que la première commande. Seulement, le film
d'un DVD est coupé en fichiers d'un gigaoctet, que ffmpeg met bout à bout si on les nomme ainsi :

```
qtgmc "concat:VTS_01_1.VOB|VTS_01_2.VOB" dvd-50p.mp4
```

**Un caméscope HD** en 1080i, AVCHD ou HDV :

```
qtgmc 00001.MTS 00001-50p.mp4 Preset=Faster
```

Il y a cinq fois plus de pixels, donc cinq fois plus de calcul ; et, -Vit- le disait lui-même,
la HD gagne peu aux préréglages les plus lents.

**Une vidéo qu'on va monter**, dans DaVinci Resolve par exemple :

```
qtgmc video.mpg video-50p.mov -- -c:v ffv1 -level 3 -g 1 -c:a pcm_s16le
```

L'image et le son y restent intacts, et [Resolve sait lire
FFV1](https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_21_Supported_Codec_List.pdf).
Si votre logiciel de montage ne le lit pas, mettez `prores_ks -profile:v 3`, c'est-à-dire ProRes, à
la place de `ffv1 -level 3 -g 1` : la perte ne se voit pas. Comptez une cinquantaine de gigaoctets
par heure. Le projet se règle alors sur 50 images par seconde ; s'il doit rester à 25, ajoutez
`FPSDivisor=2` avant les deux tirets.

**Une capture en 10 bits ou plus**, en ProRes ou en v210 par exemple, passe avec toutes ses nuances.
Il faut seulement l'enregistrer dans un format qui sache les garder, ce que ne sait pas le mp4 fait
par défaut :

```
qtgmc capture.mov capture-50p.mkv -- -c:v ffv1 -level 3 -g 1 -c:a copy
```

Une vidéo de 10 bits demande moitié plus de temps qu'une de 8, et une vidéo de 16 bits deux tiers de
plus.

**Une vidéo déjà progressive qui scintille**, parce qu'on l'a mal désentrelacée autrefois, ou
réduite sans soin :

```
qtgmc film.mkv film-qtgmc.mkv InputType=1
```

Le nombre d'images ne change pas. S'il reste des dents, essayez `InputType=2 TFF=True`, puis
`InputType=3 TFF=True`. Une vidéo progressive saine, elle, n'a besoin de rien.

### Selon ce que vous cherchez

| Pour | Ajoutez |
|---|---|
| aller trois fois plus vite | `Preset=Faster` |
| se faire aider de la carte graphique, pour les mêmes images | `opencl=True` |
| une image moins dure, sans liseré autour des contours | `Sharpness=0.4` |
| une image plus vive | `Sharpness=1.2 SLMode=1` |
| calmer une image qui frémit encore | `TR2=3` |
| ôter du bruit | `EZDenoise=2.5` |
| l'ôter avec plus de soin, et bien plus lentement | `EZDenoise=2.5 NoisePreset=Slow` |
| voir ce qui serait ôté | `EZDenoise=2.5 ShowNoise=True` |
| garder le grain de l'original | `EZKeepGrain=1.0` |
| rester plus près de l'original | `SourceMatch=1` |
| en rester le plus près possible, deux à trois fois plus lentement | `SourceMatch=3 Lossless=2` |
| des obliques moins en escalier | `EdiMode=EEDI3+NNEDI3` |
| garder 25 images par seconde au lieu de 50 | `FPSDivisor=2` |
| les mêmes 25, au mouvement adouci par un peu de flou | `FPSDivisor=2 ShutterBlur=1 ShutterAngleSrc=30 ShutterAngleOut=180` |
| la première ou la dernière ligne qui clignote | `Border=True` |
| une vidéo montée, aux coupes nombreuses | `--scene-cuts` |
| voir tous les réglages employés, écrits sur l'image | `ShowSettings=True` |

Les valeurs sont, pour la plupart, celles que conseille
[la documentation de -Vit-](http://avisynth.nl/index.php/QTGMC), qui décrit chaque réglage et
reste la référence.

### Un mp4 deux fois plus vite

```
qtgmc video.mpg video-50p.mp4 opencl=True -- -c:v h264_qsv -q:v 22 -c:a aac
```

Quand on écrit un mp4, x264, l'encodeur, demande autant de travail que QTGMC. Les puces graphiques
en ont un tout fait, que ffmpeg sait employer. Avec lui et `opencl=True`, le petit portable passe de
27 à 62 images par seconde ; à qualité égale, le fichier est plus gros d'un cinquième. `h264_qsv`
est celui d'Intel, le seul que nous ayons mesuré. Chez NVIDIA il s'appelle `h264_nvenc`, chez AMD
`h264_amf`, chez Apple `h264_videotoolbox`, et chacun règle la qualité à sa façon :
`ffmpeg -h encoder=h264_nvenc`, par exemple, dit laquelle. Si `h264_nvenc` réclame un pilote 610 et
que votre carte est une GTX 10 ou une plus ancienne, qui ne l'aura jamais, prenez un ffmpeg d'avant
l'été 2026.

### Essayer avant de lancer

```
qtgmc video.mpg test.mp4 Preset=Draft --ss 60 --t 10
```

On prend ainsi dix secondes (`--t`), une minute après le début (`--ss`). `Preset=Draft` est grossier,
mais dix fois plus rapide : il suffit pour vérifier l'ordre des trames et le recadrage. Sur un DVD,
ffmpeg peut se plaindre du premier fragment de son, qu'il trouve coupé en deux : c'est sans conséquence.
Pour comparer deux réglages, enregistrez l'extrait avec chacun, puis regardez-les côte à côte :

```
ffmpeg -i a.mp4 -i b.mp4 -filter_complex hstack a-b.mp4
```

Si le fichier à écrire existe déjà, qtgmc s'arrête plutôt que de l'effacer ; `-y` lui dit de passer
outre.

### Tout un dossier

Sous Windows, dans PowerShell :

```
foreach ($f in dir *.mpg) { qtgmc $f.Name "$($f.BaseName)-50p.mp4" }
```

Sous Linux et macOS :

```
for f in *.mpg; do qtgmc "$f" "${f%.*}-50p.mp4"; done
```

### À la chaîne avec d'autres programmes

Un tiret à la place d'un nom de fichier désigne des images brutes, au format y4m, reçues d'un autre
programme ou envoyées à un autre. Ceci montre l'extrait aussitôt à l'écran, sans rien écrire :

```
qtgmc video.mpg - Preset=Draft --ss 60 --t 10 | ffplay -
```

Et ceci fait de qtgmc la dernière étape d'un script VapourSynth :

```
vspipe -c y4m film.vpy - | qtgmc - film-50p.mkv TFF=True
```

Les images reçues de cette façon arrivent sans le son, et VapourSynth ne dit pas quelle trame est
venue la première : d'où le `TFF`. Et sous Windows, tapez ces deux commandes dans l'invite de commandes
(`cmd`) : PowerShell 5, celui que Windows ouvre d'ordinaire, abîme les images qui passent d'un programme
à l'autre. PowerShell 7.4 et les suivants les respectent.

## Dans votre logiciel de montage, AviSynth+ ou VapourSynth

qtgmc existe aussi en **greffon**, pour qui travaille dans un autre programme. C'est le même moteur
derrière d'autres portes, et tout en un fichier là encore : ni ffmpeg, ni aucun autre greffon à
côté. Dans les [releases](../../releases), prenez l'archive `qtgmc-plugins` de votre système :
`windows-x86_64`, `linux-x86_64`, `linux-arm64`, ou `macos` pour les deux sortes de Mac. Il y a
aussi `windows-x86`, pour les programmes restés en 32 bits ; on y revient plus bas.

**Dans VapourSynth**, chargez `qtgmc_rs.dll` (`libqtgmc_rs.so` sous Linux, `libqtgmc_rs.dylib` sous
macOS), ou rangez-la dans le dossier des greffons, qui se chargent tout seuls :

```
core.std.LoadPlugin("C:/plugins/qtgmc_rs.dll")
clip = core.qtgmc.QTGMC(clip, Preset="Slower", TFF=True)
```

Les réglages sont ceux de havsfunc. Un script écrit pour lui n'a qu'un nom à changer, celui de la
fonction : il reçoit les mêmes images, à l'octet près, en un peu plus de la moitié du temps.

**Dans AviSynth+**, sous Windows, à partir de la version 3.7.1, rangez `qtgmc_rs.dll` dans
`plugins64+` :

```
AviSource("vhs.avi").AssumeTFF()
QTGMC_rs(Preset="Slower")
```

La fonction s'appelle `QTGMC_rs` pour pouvoir voisiner avec le script d'origine. Le son passe sans
qu'on y touche, et `Prefetch` est inutile : le travail est déjà réparti entre les cœurs.

**Dans VirtualDub**, sous Windows, rangez `qtgmc.vdf` dans le dossier `plugins64`, à côté du
programme ; créez-le s'il n'y est pas. Cela vaut pour VirtualDub2 et pour l'original, VirtualDub
1.9.11 ou 1.10.4. QTGMC est alors dans la liste des filtres (*Video > Filters > Add*). Mettez-le en
premier, avant tout ce qui recadre ou agrandit l'image. Il double de lui-même la cadence ; son
dialogue a les réglages courants, et une ligne où écrire les autres.

**Si votre VirtualDub ou votre AviSynth+ est de 32 bits**, prenez plutôt l'archive `windows-x86` :
`qtgmc.vdf` va alors dans `plugins32`, et `qtgmc_rs.dll` dans `plugins+`. Il lui faut Windows 10 ou
11, comme au programme. Les images sont les mêmes, à l'octet près. Mais si vous avez le choix,
préférez les 64 bits. En 32, le processeur ne prête à un programme que la moitié de ses registres,
et QTGMC va aux quatre cinquièmes de sa vitesse. Et tout doit tenir dans 2 Go : c'est bien assez
pour une cassette, et assez pour du 1080i avec tous les préréglages sauf un, `Placebo` en 4:2:2
au-delà de 8 bits. Quand la place manque, le greffon prend plus de temps ; s'il n'y arrive toujours
pas, il le dit, et votre programme garde la main.

**Dans un logiciel de montage** qui accepte les effets OpenFX, rangez le dossier `QTGMC.ofx.bundle`
là où il les cherche :

| Système | Dossier |
|---|---|
| Windows | `C:\Program Files\Common Files\OFX\Plugins` |
| macOS | `/Library/OFX/Plugins`, puis `sudo xattr -dr com.apple.quarantine QTGMC.ofx.bundle` à cet endroit |
| Linux | `/usr/OFX/Plugins` |

QTGMC figure alors parmi les effets, dans le groupe Deinterlace. Pour qu'il travaille bien :

- réglez le montage sur **le double de la cadence de la vidéo**, 50 pour 25, 59,94 pour 29,97. Le
  logiciel montre alors chaque image deux fois, et l'effet met à leur place les deux instants
  qu'elle contenait. À la cadence de la vidéo, il ne peut en donner qu'un sur les deux ;
- mettez QTGMC **en premier**, avant tout ce qui agrandit, déplace ou recolore l'image ;
- veillez à ce que le logiciel lui-même **ne désentrelace rien**. DaVinci Resolve le fait de son
  propre chef pour tout clip qu'il sait entrelacé : déclarez le clip progressif (*Clip Attributes >
  Video > Field Dominance: Progressive*). Dans VEGAS Pro, choisissez *Deinterlace method: None* et
  *Resample mode: Disable* ;
- donnez au montage **la taille de la vidéo** : Resolve et Baselight y mettent le clip avant
  d'appliquer l'effet, et dans une image étirée on ne distingue plus les trames ;
- si la vidéo a 10 bits ou davantage, cochez *16 bits* dans les réglages de l'effet. Ce que donne un
  logiciel de montage ne laisse pas voir la profondeur du fichier, et le greffon travaillerait sur 8
  bits ;
- si le mouvement va et vient par saccades, les trames sont prises à l'envers : choisissez l'autre
  ordre dans le menu *Field order*. Une cassette DV demande *Bottom field first* quand le logiciel
  n'en dit rien.

Nous l'avons essayé dans DaVinci Resolve 20.3 (la version gratuite, sous Windows), dans
[Natron](https://github.com/NatronGitHub/Natron) 2.5 et dans
[BananaV](https://github.com/acasoq-web/BananaV) 0.4. Un lecteur de doom9 [s'en sert dans
Baselight](https://forum.doom9.org/showthread.php?p=2053928#post2053928), sur un Mac. Personne ne
nous a encore parlé de VEGAS Pro : si vous vous en servez, [dites-nous](../../issues) ce qu'il en
est. Kdenlive et Shotcut ne peuvent pas l'accueillir, car le moteur qu'ils partagent ne montre à un
effet qu'une image à la fois, et il faut à QTGMC ses voisines. Pour eux, désentrelacez d'abord le
fichier.

[Une page](docs/greffons.md) raconte comment le greffon travaille dans chacun de ces programmes, à
quelle vitesse, et comment on sait que ses images sont justes.

## Ce qu'il ne fait pas

- **Les nombres à virgule.** Il calcule sur des nombres entiers, de 8 à 16 bits par composante.
  ffmpeg lui convertit les autres vidéos, et dans un logiciel de montage le greffon s'en charge ;
  dans AviSynth+ et VapourSynth, il faut d'abord convertir le clip.
- **Deux des réglages du bruit** : `Denoiser=knlmeanscl`, un débruiteur fait pour les cartes
  graphiques, et `NoiseDeint=generate`, qui tire un bruit au hasard, si bien que l'original lui-même
  ne rend pas deux fois le même.
- **Les films.** Un film de cinéma n'est pas une vidéo entrelacée. Sur un DVD européen, les deux
  trames d'une image viennent d'ordinaire du même instant, et il n'y a rien à désentrelacer ; sur
  un DVD américain, elles sont étalées sur plusieurs images, et c'est l'affaire des filtres
  `fieldmatch` et `decimate` de ffmpeg.

[`docs/ecarts.md`](docs/ecarts.md) tient la liste complète.

## Comment on sait que les images sont les mêmes

Deux programmes qui prétendent faire la même chose peuvent se servir de juge l'un à l'autre. Le
port et havsfunc r33 reçoivent donc les mêmes vidéos et les mêmes réglages, et l'on compare
leurs sorties octet par octet : 433 cas choisis, chaque réglage y ayant son tour ; 354 pour le
seul interpolateur, NNEDI3 ; 4 200 tirés au sort, la vidéo comme les réglages. Partout où
l'original a une réponse, le port donne la même. Les outils sont dans [`tools/`](tools), pour qui
voudrait [refaire l'expérience](docs/verification.md). Et pour qui n'a pas VapourSynth, `cargo test`
dessine quatre petits films, de 8, 10 et 16 bits, les désentrelace de cinquante façons, et retrouve
l'empreinte des images de havsfunc. Le greffon passe par les mêmes cinquante façons dans un vrai
VapourSynth, sur chacune des cinq sortes de machines pour lesquelles nous publions, et dans un vrai
AviSynth+, de 64 et de 32 bits.

Au-delà de 8 bits, l'original lui-même fait quelques erreurs : certains de ses seuils ne grandissent
pas comme les nombres, et l'image sort un peu trop claire, ou garde presque tout son bruit. Là, le
port ne le suit pas. On le compare à un havsfunc corrigé aux mêmes endroits, et nulle part ailleurs.
[Une page](docs/ecarts.md#au-delà-de-8-bits) dit lesquels, et comment on sait que la correction est
la bonne.

Une nuance : certains greffons de l'original arrondissent autrement d'une famille de processeurs
à l'autre. Le port suit leur calcul AVX2, celui de presque tous les PC, et s'y tient partout :
sur un Mac à puce M5 Pro, 388 rendus sur 388 étaient ceux du PC.

## Compiler

Il faut un Rust récent, que [rustup](https://rustup.rs) installe, et rien d'autre :

```
cargo test --release
cargo build --release
```

Le programme est dans `target/release`. Il reconnaît lui-même ce que sait faire le processeur :
aucune option de compilation n'est nécessaire. Le greffon se compile à part, par
`cargo build --release -p qtgmc-plugin`.

## Documents

- [`docs/comprendre.md`](docs/comprendre.md) : le guide, de la trame jusqu'aux derniers réglages.
- [`docs/essais.md`](docs/essais.md) : ce que nous avons tenté pour faire mieux que QTGMC, et ce
  qui en est resté.
- [`docs/ecarts.md`](docs/ecarts.md) : ce qui manque au port, ce qu'il fait autrement, et les sept
  points où havsfunc s'éloignait déjà du script de -Vit-.
- [`docs/verification.md`](docs/verification.md) : ce qui a été comparé, comment le refaire, et
  les mesures de vitesse.
- [`docs/pipeline-qtgmc.md`](docs/pipeline-qtgmc.md) : la chaîne d'origine, opération par
  opération, et comment on l'a rendue rapide.
- [`docs/carte-graphique.md`](docs/carte-graphique.md) : ce que `opencl=True` confie à la carte
  graphique, et pourquoi les images n'y changent pas.
- [`docs/greffons.md`](docs/greffons.md) : le greffon, comment il se loge dans un logiciel de
  montage, dans AviSynth+ et dans VapourSynth, et à quelle vitesse il y va.
- [`docs/znedi3-port.md`](docs/znedi3-port.md), [`docs/eedi3-port.md`](docs/eedi3-port.md),
  [`docs/debruiteurs.md`](docs/debruiteurs.md) et [`docs/arm.md`](docs/arm.md) : l'arithmétique de
  chaque greffon, et le port sur les puces d'Apple.

## Licence, auteur et crédits

[GPL, version 2 seulement](LICENSE). Le programme est traduit de programmes que leurs auteurs ont
donnés, presque tous sous cette licence : la [page des crédits](CREDITS.md) les nomme un par un,
avec ce qui vient de chacun. Le mérite de QTGMC revient à Didée, à -Vit-, et à ceux qui en ont
écrit les greffons.

Conçu et architecturé par Nicolas Martin ([@nico579](https://github.com/nico579)). Code développé
avec l'assistance de Claude (Anthropic) comme outil de développement.
