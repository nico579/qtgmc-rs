# Port de znedi3 r3.3 (NNEDI3) : l'arithmétique à reproduire

La référence charge `vsznedi3.dll` r3.3 (venv, `plugins/vsrepo`) sur un i3-8130U :
AVX2 et FMA, pas d'AVX-512. Avec `cpu=AUTO_64B`, znedi3 choisit donc les noyaux
de `x86/kernel_avx_common.h` compilés avec `USE_FMA=1`, et non le noyau C.
Pour être exact au bit près, c'est ce noyau-là qu'il faut suivre : il remplace
`1/(1+|x|)` par une réciproque matérielle, `exp` par un polynôme, et somme dans
un ordre propre au découpage en registres.

## Paramètres effectifs (QTGMC Slower)

`nsize=1` (fenêtre 16x6), `nns=1` (32 neurones), `qual=1`, `etype=0`, `pscrn=2`
(prescreener « new » niveau 0), `int16_prescreener=0`, `int16_predictor=0`,
`exp=0`. havsfunc appelle `nnedi3(Input, field=3 si TFF sinon 2, planes=[0,1,2])`,
et `ChromaEdi='nnedi3'` ajoute `nsize=4, nns=0, qual=1` sur les plans 1 et 2.

## Poids

`nnedi3_weights.bin`, 13 574 928 octets, SHA-256 `27f38243...82251d42`, identique
au fichier du plugin de référence. Ordre de lecture : `read_nnedi3_weights`
(weights.cpp). Les noyaux du prescreener « new » sont stockés mélangés :
`kernel_l0[n][k] = brut[(k/8)*32 + n*8 + k%8]`, `kernel_l1[n][k] = brut[k*4 + n]`.

Préparation (`subtract_mean`), moyennes par `std::accumulate` en double, dans l'ordre :

- prescreener : `kernel_l0[n][k] = (float)((x - moyenne_n) / 127.5)`, biais inchangés ;
- prédicteur : `filtre_moyen[k] = Σ_nn (softmax[nn][k] - moy_softmax[nn]) / nns` en double ;
  `softmax[nn][k] -= (float)(moy_softmax[nn] + filtre_moyen[k])` (soustraction en float) ;
  `elliott[nn][k] -= (float)moy_elliott[nn]` ; biais softmax `-= (float)moyenne des biais` ;
  biais elliott inchangés.

## Rembourrage et parité

32 colonnes de chaque côté et 3 lignes, bord répété. La ligne rembourrée `i` lit la
ligne de trame `clamp(i - (3 - p), 0, h-1)`, avec `p = 1` quand on garde la trame
du haut. La ligne `k` de la trame interpolée est la ligne rembourrée `k+3` ; elle
s'écrit en ligne `2k+1` de l'image si la trame du haut est gardée, `2k` sinon.
Le prescreener et la cubique lisent les lignes rembourrées `k+1..k+4`, le prédicteur
16x6 les lignes `k..k+5` et les colonnes `x-7..x+8`.

## Prescreener « new » (255 = cubique, 0 = prédicteur)

Par groupes de 4 pixels `g..g+3`, alignés sur la colonne 0 de l'image, fenêtre
colonnes `g-6..g+9` sur 4 lignes `r0..r3`. Pour le neurone `n` et la voie `l = 0..7` :

    t[l] = k0[n][l]*r0[l]                       (mul)
    puis fma, dans cet ordre : k0[n][16+l]*r1[l], k0[n][32+l]*r2[l], k0[n][48+l]*r3[l],
    k0[n][8+l]*r0[8+l], k0[n][24+l]*r1[8+l], k0[n][40+l]*r2[8+l], k0[n][56+l]*r3[8+l]
    S = ((t0+t1)+(t2+t3)) + ((t4+t5)+(t6+t7))
    a[n] = elliott(S + b0[n])
    u[n] = ((k1[n][0]*a0 + k1[n][1]*a1) + (k1[n][2]*a2 + k1[n][3]*a3)) + b1[n]   (mul puis add, sans fma)
    pixel g+n : 255 si u[n] > 0, sinon 0

`elliott(x) = x * rcp24(1 + |x|)`, avec `r = rcp_ps(d)` (approximation matérielle)
et `rcp24(d) = fma(r, fnmadd(d, r, 1), r)`.

## Prédicteur (pixels où le prescreener vaut 0)

- Somme et somme des carrés des 96 valeurs en double : entiers, donc exactes.
- `m = Σ * (1.0/96)` et `q = Σ² * (1.0/96)` en double ; `var = fnmadd(m, m, q)`.
  Si `var < FLT_EPSILON`, écart et inverse valent 0. Sinon `v = (float)var`,
  `r = rsqrt_ps(v)`, `inv = (0.5*r) * fnmadd(v*r, r, 3)`, `écart = inv * v`.
  Moyenne : `(float)m`.
- Neurone `r` (32 softmax puis 32 elliott) : `acc = 0`, puis `acc = fma(w[j][r], x[j], acc)`
  pour `j = 0..95` dans l'ordre (pixels bruts, non centrés) ; `act = fma(inv, acc, biais[r])`.
- Softmax : `x = signe(x) * min(|x|, 80)`, puis exp approchée :
  `y = fma(12102203.1615614f, x, 1065353216f)`, `bits = cvtt(y)` (troncature),
  `i = bits & 0x7F800000`, `f = (bits & 0x007FFFFF) | 0x3F800000`,
  `p` = Horner en fma sur `EXP2F_X_PLUS1_REMEZ[4..0]`, résultat `i * p`.
- wae5, voies `l = 0..7`, pour `i = 0, 8, 16, 24` :
  `vs[l] = fma(s[i+l], elliott(e[i+l]), vs[l])`, `ws[l] = ws[l] + s[i+l]`,
  puis la réduction `((L0+L1)+(L2+L3)) + ((L4+L5)+(L6+L7))`.
- `v = (vs*5)/ws`, `v = fma(écart, v, moyenne)` ; si non `ws > 1e-10`, `v = moyenne`.
- Stockage : arrondi au pair le plus proche, saturation 0..255.

## Cubique (pixels où le prescreener vaut 255)

`acc = (-3/32)*r0`, puis `fma(19/32, r1)`, `fma(19/32, r2)`, `fma(-3/32, r3)`. Les quatre
pixels sont entiers : aucune de ces opérations n'arrondit, et le port écrit simplement
`(19(r1 + r2) - 3(r0 + r3)) / 32`.

## Le port

`src/nnedi3.rs` en est la page de garde. Le petit réseau, le prescreener de znedi3, y
devient le trieur (`screen.rs`) et le grand le prédicteur (`predict.rs`) ; `arith.rs` tient
les approximations de znedi3, `weights.rs` la lecture des poids, `rows.rs` les lignes
rembourrées. Chaque calcul s'y lit une fois, en Rust ordinaire. Quatre boucles sont écrites
une seconde fois avec les instructions du processeur, dans `avx2.rs` et dans `neon.rs`, et des
essais comparent les deux écritures bit pour bit.

### N'arrondir qu'une fois

znedi3 multiplie et additionne d'une seule instruction, FMA, qui n'arrondit qu'à la fin.
Tout processeur ne l'a pas, et le port doit rendre les mêmes octets sur tous : il fallait donc
savoir s'en passer (`src/fma.rs`).

La bibliothèque C offre bien une fonction `fmaf`, mais celle de MinGW, avec laquelle le port se
compile sous Windows, arrondit deux fois dans un cas sur trois ; et quand le produit et le
nombre ajouté se compensent presque, l'erreur a atteint 1,6 %. Celle de la crate `libm` est
juste. Elle cache pourtant un piège : sur un processeur récent, elle prend d'elle-même
l'instruction. Les essais comparaient donc l'instruction à elle-même, et croyaient éprouver le
calcul des processeurs qui ne l'ont pas. L'option `force-soft-floats`, activée pour les seuls
essais, l'en empêche.

Reste la vitesse, car le grand réseau enchaîne six mille de ces opérations par pixel
difficile. Une remarque la sauve en partie. En double précision, le produit d'un poids par un
pixel est exact, et la somme l'est presque toujours : le passage en simple précision est alors
le seul arrondi, celui qu'on voulait. On calcule donc trente-deux neurones de front sans
précaution, on vérifie d'un coup que rien ne s'est perdu, et on ne reprend avec soin que dans
le cas contraire : une fois sur deux mille, sur les images de la cassette.

Le prix reste lourd. Quand on lui interdit AVX2 et FMA, qui manquent aux processeurs Intel
d'avant 2013 et à de petits modèles vendus jusqu'en 2021, le programme met 21 secondes, au lieu
de 1,4, à traiter 50 images de la cassette avec la commande conseillée, et ce réseau en prend
presque tout. Les octets sont les mêmes.

### Refaire l'estimation d'Intel

Les instructions `rcpps` et `rsqrtps` estiment un inverse en quelques cycles, à quatre
dix-millièmes près, et znedi3 affine ensuite. L'estimation n'est pas normalisée, chaque fabricant a
la sienne, et ARM en a une autre : il fallait savoir refaire celle d'Intel (`src/simd.rs`).

Elle suit une règle simple, qu'Intel ne publie pas. Pour l'inverse, le processeur ne regarde que
les onze premiers bits de la mantisse ; il prend le milieu de l'intervalle qu'ils désignent, et
rend l'inverse de ce milieu, arrondi à douze bits. Pour l'inverse de la racine, il fait de même
avec dix bits. On l'a trouvée en interrogeant le processeur sur toutes les mantisses ; elle n'en
manque aucune, et un essai le refait sur six exposants. La division s'y fait en double
précision : en simple, son arrondi s'ajoute à celui de la réponse, et une valeur sur 2 048 tombe
du mauvais côté.

Avec un inverse exact, que le port prenait d'abord hors d'Intel, 7 images sur 40 avaient un
pixel qui différait d'un niveau (PSNR 112 dB).

### Ce que la vitesse a demandé

Le compilateur ne met pas de lui-même huit pixels de front dans ces boucles : l'estimation et la
conversion tronquée l'en empêchent. D'où les noyaux, qui suivent ceux de znedi3. Trois idées y
comptent, et toutes trois reviennent à lire moins.

Le grand réseau devine six pixels à la fois, seize neurones par seize neurones. Chaque poids lu
sert ainsi six fois, et les douze sommes en cours tiennent encore dans les seize registres.

Il n'en devinait d'abord que quatre, et sa vitesse était une loterie : après un changement sans
rapport ailleurs dans le programme, le même code machine mettait, pour le même travail, 340
millièmes de seconde au lieu de 230. Le processeur a deux unités pour multiplier et ajouter. Chacune
peut commencer une opération à chaque cycle, mais n'en rend le résultat que quatre cycles plus tard,
et une somme doit attendre le sien pour continuer. Il faut donc huit sommes en cours pour que
personne n'attende ; quatre pixels en donnaient huit, tout juste, et le moindre contretemps se
payait. Avec douze, il reste du jeu : quatre compilations différentes ont mis de 229 à 235
millièmes. Les bibliothèques de calcul matriciel, BLIS ou OpenBLAS, ont la même forme pour la même
raison. Sur ARM, où les registres sont deux fois plus courts mais deux fois plus nombreux, quatre
pixels font déjà seize sommes.

Le trieur juge huit pixels par tour, en deux groupes de quatre qui avancent ligne par ligne.
Traités l'un après l'autre, ils demandaient 80 lectures pour 64 multiplications, car leurs 32
registres de poids ne tiennent pas dans les 16 du processeur, et c'est la lecture qui limitait
tout. Ensemble, ils n'en demandent que 48.

Les poids commencent enfin sur une ligne de cache, comme dans znedi3 : posés de travers, un
registre sur deux coûterait deux lectures (`aligned.rs`).

znedi3 recopie chaque fenêtre dans un tampon avant de l'examiner. Le port lit les pixels là où
ils sont ; ce n'est pas plus rapide, mais c'est un tampon de moins à comprendre. Qui voudrait
remettre la recopie se méfiera du compilateur : il la reconnaît, et la remplace par un appel à la
fonction générale de la bibliothèque C, un par ligne de la fenêtre, ce qui coûte quelques pour
cent.

Mesurés l'un après l'autre sur les mêmes images de la cassette, sur un fil, znedi3 met 107,8 ms
et le port 97,4. Sans trieur, quand le grand réseau voit tous les pixels, znedi3 garde l'avantage
(356 ms contre 395) ; QTGMC, qui laisse le trieur par défaut, ne passe pas par là.

## Au-delà de 8 bits

Les deux réseaux calculent en nombres à virgule, où un pixel de 16 bits entre sans rien perdre. Une
fois les lignes lues, tout se passe donc comme sur 8 bits, et aussi vite. Il n'y a que deux
différences.

Le contraste d'une fenêtre se tire de la somme des carrés de ses pixels, que znedi3 fait en double
précision. Sur 8 bits le port s'en dispense, car elle tient sans perte dans la simple ; avec plus de
bits elle n'y tient plus, et il fait comme znedi3.

Et la réponse doit s'arrêter au blanc. Entre une raie noire et une raie blanche, la courbe et le
réseau montent volontiers au-dessus. znedi3 ne les arrête qu'au plus grand nombre de 16 bits,
65 535, même si la vidéo n'en a que 10 et que le blanc y vaut 1 023. Le port s'arrête au blanc
([`ecarts.md`](ecarts.md#au-delà-de-8-bits)).

## Ce qu'on obtient selon le matériel

- tout processeur Intel de 64 bits, avec ou sans AVX2 : les octets de znedi3 r3.3 en AVX2, ce que
  confirme Intel SDE en imitant un Pentium 4 et un Sandy Bridge, qui n'ont pas FMA ;
- AMD : les mêmes, à la table de `rcpps` près, propre au fabricant ;
- une puce graphique, avec `opencl=True` : ceux du processeur qu'elle seconde, dont elle reçoit la
  table (`docs/carte-graphique.md`) ;
- ARM et les autres : la réponse d'Intel, refaite par le calcul, donc les mêmes octets. Un Mac à
  puce M5 Pro l'a confirmé : 388 rendus sur 388 y sont ceux du PC (`docs/arm.md`) ;
- znedi3 lui-même n'est pas reproductible : sans AVX2 il prend ses noyaux SSE, avec AVX-512 un
  autre encore, et chacun arrondit autrement.

`tools/sweep_nnedi3.py` compare znedi3 et le port sur tout ce que QTGMC peut demander : nsize de
0 à 6, nns de 0 à 4, qual 1 et 2, pscrn de 0 à 4, et le chemin `ChromaEdi='nnedi3'`. Les 354 cas
sont identiques. Lancé un jour par mégarde sur un programme aux inverses exacts, il a trouvé 107
cas où un ou deux pixels diffèrent d'un niveau : voilà ce que coûterait, sur ARM, de ne pas
refaire l'estimation d'Intel.
