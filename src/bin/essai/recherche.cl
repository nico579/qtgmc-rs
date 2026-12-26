// La recherche du mouvement de QTGMC, pour une carte graphique : MAnalyse, avec un hexagone puis un tour de
// carré dans l'image entière, et deux tours de carré dans les images réduites (`mvtools::search`).
//
// Les blocs d'un champ se suivent en serpentin, et chacun part de ce qu'a trouvé le précédent : on ne peut pas
// les chercher à la fois. Mais un bloc essaie ses vecteurs par lots, et les vecteurs d'un lot ne s'attendent
// pas. Un groupe de fils mène donc un champ, chaque lot jugé d'un coup, et la carte mène beaucoup de champs.
//
// Huit fils comparent un même bloc. Ou bien chacun prend deux lignes de luma et une de chroma (BY_ROWS), ou
// bien une colonne de quatre octets, sur la moitié de la hauteur : des fils voisins lisent alors des octets
// voisins. Rien n'est rangé dans un tableau de fil, que les compilateurs mettent volontiers en mémoire.
//
// Donnés à la compilation : FINEST, si l'on cherche dans
// l'image entière, où les vecteurs comptent en 2^BITS parts de pixel ; NBX, les blocs d'une de ses rangées ;
// SPAN, l'étendue des vecteurs d'une image réduite ; PNEW, PZERO, PGLOBAL et BADSAD, les réglages de MAnalyse.
// Les blocs font 16 pixels de côté, se recouvrent de moitié, et la chroma est en 4:2:0.

#define LOT 8
#define SHARE 8
#define GROUP (LOT * SHARE)
#define STEP 8
#ifdef BY_ROWS
#define LUMA_ROWS 2
#define CHROMA_ROWS 1
#else
#define LUMA_ROWS 8
#define CHROMA_ROWS 4
#endif
#define PART ((1 << BITS) - 1)
// L'hexagone, puis le carré, chacun autour du meilleur ; ou les deux tours de carré à la fois.
#define ROUNDS (FINEST ? 2 : 1)
#define LOTS (FINEST ? 1 : 3)

// Un niveau de la pyramide. `luma` et `uv` sont la place de son coin dans une image, en octets, et `*_plane`
// ce qui sépare deux sous-plans ; `vectors`, le rang de son premier vecteur dans un champ.
typedef struct {
    int nbx, nby, right, bottom, margin_x, margin_y, bits;
    int luma, luma_plane, pitch, uv, uv_plane, uv_pitch;
    int vectors, lambdas, finest, coarsest;
} Level;

// Un vecteur sur deux mots : x et y dans le premier, sa SAD dans le second.
inline int2 unpack(int2 v) { return (int2)(v.x << 16 >> 16, v.x >> 16); }
inline int2 pack(int2 v, uint sad) { return (int2)((v.x & 0xffff) | v.y << 16, sad); }

// Quatre octets, ou seize, qui commencent n'importe où.
inline uint four(global const uint *images, uint at) {
    uint2 two = vload2(0, images + (at >> 2));
    uint shift = (at & 3) * 8;
    return two.x >> shift | two.y << 1 << (31 - shift);
}
inline uint4 sixteen(global const uint *images, uint at) {
    uint word = at >> 2, shift = (at & 3) * 8;
    uint4 low = vload4(0, images + word);
    uint4 high = (uint4)(low.yzw, images[word + 4]);
    return low >> shift | high << 1 << (31 - shift);
}

inline uint sad4(uint a, uint b) {
#ifdef FOUR_BYTES
    uint sum;
    asm("vabsdiff4.u32.u32.u32.add %0, %1, %2, %3;" : "=r"(sum) : "r"(a), "r"(b), "r"(0));
    return sum;
#else
    uchar4 d = abs_diff(as_uchar4(a), as_uchar4(b));
    return (uint)d.x + d.y + d.z + d.w;
#endif
}
inline uint sad16(uint4 a, uint4 b) { return sad4(a.x, b.x) + sad4(a.y, b.y) + sad4(a.z, b.z) + sad4(a.w, b.w); }

// Ce que ce fil lit dans un bloc : douze fois quatre octets, la luma puis la chroma. `luma` et `uv` sont la
// place des premiers.
inline uint16 read(global const uint *images, const Level *g, int luma, int uv) {
#ifdef BY_ROWS
    return (uint16)(sixteen(images, luma), sixteen(images, luma + g->pitch), sixteen(images, uv), (uint4)0);
#else
    const int y = g->pitch, c = g->uv_pitch;
    return (uint16)(four(images, luma), four(images, luma + y), four(images, luma + 2 * y), four(images, luma + 3 * y),
        four(images, luma + 4 * y), four(images, luma + 5 * y), four(images, luma + 6 * y), four(images, luma + 7 * y),
        four(images, uv), four(images, uv + c), four(images, uv + 2 * c), four(images, uv + 3 * c), (uint4)0);
#endif
}

// La part de ce fil dans la comparaison du bloc source `here` avec celui où mène `v` : la luma dans les seize
// bits du bas, la chroma dans ceux du haut.
inline uint compare(global const uint *images, const Level *g, int luma, int uv, int2 v, uint16 here) {
    int2 q = v >> BITS, w = v / 2, r = w >> BITS;
    luma += ((v.x & PART) | (v.y & PART) << BITS) * g->luma_plane + q.y * g->pitch + q.x;
    uv += ((w.x & PART) | (w.y & PART) << BITS) * g->uv_plane + r.y * g->uv_pitch + 2 * r.x;
    uint16 there = read(images, g, luma, uv);
    return sad16(here.s0123, there.s0123) + sad16(here.s4567, there.s4567) + (sad16(here.s89ab, there.s89ab) << 16);
}

inline uint far_from(int2 a, int2 b) {
    int2 d = a - b;
    return d.x * d.x + d.y * d.y;
}

inline int allowed(int2 v, int2 least, int2 most) { return all(v >= least) && all(v <= most); }

// Le point de rang `i` parmi ceux qu'on essaie autour du meilleur, dans l'ordre de MVTools : l'hexagone, dont
// le dernier est répété, le premier tour de carré, puis le second, en deux lots. Chaque chiffre vaut 2 de trop.
constant uint ACROSS[4] = {0x11134310, 0x33113122, 0x40332211, 0x44004040};
constant uint DOWN[4] = {0x00002442, 0x31312231, 0x11404040, 0x40403322};
inline int2 around(int lot, int i) {
    return (int2)(ACROSS[lot] >> 4 * i & 15, DOWN[lot] >> 4 * i & 15) - 2;
}

// Le vecteur de départ de rang `i`.
inline int2 start(int i, int2 drift, int2 expected, int2 middle, int2 a, int2 b, int2 c) {
    int2 four = i == 0 ? (int2)(0, 0) : i == 1 ? drift : i == 2 ? expected : middle;
    return i < 4 ? four : i == 4 ? a : i == 5 ? b : c;
}

inline uint sum_of(local const uint *parts) {
    uint8 all = vload8(0, parts);
    uint4 four = all.lo + all.hi;
    return four.x + four.y + four.z + four.w;
}

inline uint least_of(local const uint8 *costs) {
    uint8 all = costs[0];
    if (LOTS > 1) all = min(all, min(costs[1], costs[LOTS - 1]));
    uint4 four = min(all.lo, all.hi);
    uint2 two = min(four.lo, four.hi);
    return min(two.x, two.y);
}

// Cherche les vecteurs d'un niveau. `pairs` dit, pour chaque champ, d'où il part et où il cherche ; `lambdas`,
// ce que coûte de s'éloigner d'un vecteur attendu, d'après la moitié de sa SAD ; `drifts`, le mouvement de
// toute l'image. `wide` compte les blocs qu'il aurait fallu chercher plus largement.
kernel __attribute__((reqd_work_group_size(GROUP, 1, 1)))
void search(global const uint *images, int image_size, global const int2 *pairs, constant Level *levels, int level,
            global const uint *lambdas, global int2 *vectors, int field_size, global const int2 *drifts,
            global int *wide) {
    const Level g = levels[level];
    const int field = get_group_id(0), me = get_local_id(0), candidate = me / SHARE, share = me % SHARE;
    // Les octets de ce fil, dans l'image source et dans celle où l'on cherche.
#ifdef BY_ROWS
    const int luma = g.luma + share * LUMA_ROWS * g.pitch, uv = g.uv + share * CHROMA_ROWS * g.uv_pitch;
#else
    const int luma = g.luma + share % 4 * 4 + share / 4 * LUMA_ROWS * g.pitch;
    const int uv = g.uv + share % 4 * 4 + share / 4 * CHROMA_ROWS * g.uv_pitch;
#endif
    const int source = pairs[field].x * image_size, target = pairs[field].y * image_size;
    global int2 *mine = vectors + field * field_size + g.vectors;
    global const uint *prices = lambdas + g.lambdas;
    const int nbx = g.nbx, nby = g.nby, coarsest = g.coarsest;
    const int2 margin = (int2)(g.margin_x, g.margin_y), end = (int2)(g.right, g.bottom);
    int2 drift = coarsest ? (int2)(0, 0) : drifts[field];
    int missed = 0;
    // La rangée en cours, celle du dessous, dont on n'a que la prédiction, et celle du dessus ; puis ce que
    // coûte de s'éloigner de chaque vecteur prédit.
    local int2 rows[3][NBX];
    local uint tolls[3][NBX];
    // Un groupe écrit les parts, les chefs de lot en tirent les coûts, et tous lisent les coûts. Deux
    // attentes suffisent : personne n'écrit de nouvelles parts avant que les chefs n'aient fini de lire les
    // anciennes, ni de nouveaux coûts avant que tous n'aient lu les précédents.
    local uint parts[LOTS * GROUP], sads[LOTS * LOT];
    local uint8 costs[LOTS];

    for (int by = -1; by < nby; by++) {
        local int2 *here_row = rows[(by + 3) % 3], *below = rows[(by + 1) % 3], *above = rows[(by + 2) % 3];
        local const uint *toll = tolls[(by + 3) % 3];
        if (by + 1 < nby) {
            local uint *toll_below = tolls[(by + 1) % 3];
            for (int i = me; i < nbx; i += GROUP) {
                int2 v = coarsest ? (int2)(0, 0) : mine[(by + 1) * nbx + i];
                below[i] = v;
                toll_below[i] = by < 0 ? 0 : prices[v.y >> 1];
            }
        }
        barrier(CLK_LOCAL_MEM_FENCE);
        if (by < 0) continue;
        const int forward = !(by & 1);
        int2 last = 0;
        for (int rank = 0; rank < nbx; rank++) {
            const int bx = forward ? rank : nbx - 1 - rank, after = forward ? bx + 1 : bx - 1;
            // Où doivent rester les vecteurs de ce bloc.
            const int2 before = (int2)(bx, by) * STEP;
            const int2 least = -((before + margin) << BITS), most = ((end - before + margin) << BITS) - 1;

            // Les vecteurs de départ.
            const int inside = after >= 0 && after < nbx;
            const int2 up = by > 0 ? above[bx] : (int2)(0, 0);
            const int2 next = !inside ? (int2)(0, 0)
                            : by + 1 < nby ? below[after] : by > 0 ? above[after] : (int2)(0, 0);
            const int2 a = clamp(unpack(last), least, most), b = clamp(unpack(up), least, most);
            const int2 c = clamp(unpack(next), least, most);
            const int2 middle = by > 0 ? max(min(a, b), min(max(a, b), c)) : a;
            int2 expected = middle;
            uint lambda;
            if (coarsest) {
                lambda = by > 0 ? prices[max(max(last.y, up.y), next.y) >> 1] : 0;
            } else {
                expected = clamp(unpack(here_row[bx]), least, most);
                lambda = toll[bx];
            }
            drift = clamp(drift, least, most);

            // La part de ce fil dans le bloc source.
            const int in_luma = luma + before.y * g.pitch + before.x, in_uv = uv + before.y / 2 * g.uv_pitch + before.x;
            const uint16 here = read(images, &g, source + in_luma, source + in_uv);

            int2 v = start(candidate, drift, expected, middle, a, b, c);
            parts[me] = compare(images, &g, target + in_luma, target + in_uv, v, here);
            barrier(CLK_LOCAL_MEM_FENCE);
            if (share == 0) {
                uint sum = sum_of(parts + me), sad = (sum & 0xffff) + (sum >> 16);
                uint more = candidate == 0 ? PZERO * sad : candidate == 1 ? PGLOBAL * sad
                          : candidate == 2 ? 0 : lambda * far_from(v, expected);
                sads[candidate] = sad;
                ((local uint *)costs)[candidate] = (sad + (more >> 8)) << 5 | candidate;
                for (int i = 1; i < LOTS; i++) ((local uint *)costs)[i * LOT + candidate] = ~0u;
            }
            barrier(CLK_LOCAL_MEM_FENCE);
            uint cheapest = least_of(costs), sad = sads[cheapest & 31], cost = cheapest >> 5;
            int2 best = start(cheapest & 31, drift, expected, middle, a, b, c);

            // Les vecteurs nouveaux, autour de lui.
            for (int round = 0; round < ROUNDS; round++) {
                const int first = FINEST ? round : 1;
                for (int lot = 0; lot < LOTS; lot++) {
                    v = best + around(first + lot, candidate);
                    parts[lot * GROUP + me] = allowed(v, least, most)
                        ? compare(images, &g, target + in_luma, target + in_uv, v, here) : 0;
                }
                barrier(CLK_LOCAL_MEM_FENCE);
                if (share == 0) {
                    for (int lot = 0; lot < LOTS; lot++) {
                        const int i = lot * LOT + candidate;
                        v = best + around(first + lot, candidate);
                        uint sum = sum_of(parts + lot * GROUP + me), y = sum & 0xffff, uv = sum >> 16;
                        uint price = y + (PNEW * y >> 8) + uv + (PNEW * uv >> 8)
                                   + (lambda * far_from(v, expected) >> 8);
                        sads[i] = y + uv;
                        ((local uint *)costs)[i] = allowed(v, least, most) ? price << 5 | i : ~0u;
                    }
                }
                barrier(CLK_LOCAL_MEM_FENCE);
                cheapest = least_of(costs);
                if (cheapest >> 5 < cost) {
                    const int won = cheapest & 31;
                    cost = cheapest >> 5;
                    sad = sads[won];
                    best += around(first + won / LOT, won % LOT);
                }
            }
            missed += by * nbx + bx > 1 && sad > BADSAD;
            last = pack(best, sad);
            if (me == 0) here_row[bx] = last;
        }
        barrier(CLK_LOCAL_MEM_FENCE);
        for (int i = me; i < nbx; i += GROUP) mine[by * nbx + i] = here_row[i];
    }
    if (me == 0 && missed) atomic_add(wide, missed);
}

// La valeur la plus fréquente d'une coordonnée, la plus petite à égalité.
inline int most_frequent(local uint *times, local uint *scratch, global const int2 *from, int count, int axis) {
    const int me = get_local_id(0);
    for (int i = me; i < SPAN; i += GROUP) times[i] = 0;
    barrier(CLK_LOCAL_MEM_FENCE);
    for (int i = me; i < count; i += GROUP) {
        int2 v = unpack(from[i]);
        atomic_inc(&times[SPAN / 2 + (axis ? v.y : v.x)]);
    }
    barrier(CLK_LOCAL_MEM_FENCE);
    uint highest = 0;
    for (int i = me; i < SPAN; i += GROUP) highest = max(highest, times[i] << 16 | (0xffff - i));
    scratch[me] = highest;
    barrier(CLK_LOCAL_MEM_FENCE);
    for (int i = 0; i < GROUP; i++) highest = max(highest, scratch[i]);
    barrier(CLK_LOCAL_MEM_FENCE);
    return 0xffff - (int)(highest & 0xffff) - SPAN / 2;
}

inline int total(local uint *scratch, int part) {
    const int me = get_local_id(0);
    int sum = 0;
    scratch[me] = part;
    barrier(CLK_LOCAL_MEM_FENCE);
    for (int i = 0; i < GROUP; i++) sum += (int)scratch[i];
    barrier(CLK_LOCAL_MEM_FENCE);
    return sum;
}

typedef struct { int own, other, edge; int2 weights; } Pair;

inline Pair pair_of(int rank, int count) {
    Pair p;
    rank = min(rank, 2 * count - 1);
    p.own = rank / 2;
    p.edge = rank == 0 || rank == 2 * count - 1;
    p.other = p.edge ? p.own : rank & 1 ? p.own + 1 : p.own - 1;
    int weight = rank & 1 ? 3 * 16 - 2 * STEP : 3 * 16 - 4 * STEP;
    p.weights = (int2)(weight, 4 * STEP - weight);
    return p;
}

// Ce que le niveau `level + 1` apprend au niveau `level` : le mouvement de toute l'image, et où chercher chaque
// bloc (`mvtools::search::predict`).
kernel __attribute__((reqd_work_group_size(GROUP, 1, 1)))
void predict(constant Level *levels, int level, global int2 *vectors, int field_size, global int2 *drifts) {
    constant Level *fine = &levels[level], *coarse = &levels[level + 1];
    const int field = get_group_id(0), me = get_local_id(0), count = coarse->nbx * coarse->nby;
    global const int2 *from = vectors + field * field_size + coarse->vectors;
    global int2 *to = vectors + field * field_size + fine->vectors;
    local uint times[SPAN], scratch[GROUP];

    int2 centre;
    centre.x = most_frequent(times, scratch, from, count, 0);
    centre.y = most_frequent(times, scratch, from, count, 1);
    int2 sum = 0;
    int near = 0;
    for (int i = me; i < count; i += GROUP) {
        int2 v = unpack(from[i]);
        if (all(abs(v - centre) < 6u)) {
            sum += v;
            near++;
        }
    }
    sum.x = total(scratch, sum.x);
    sum.y = total(scratch, sum.y);
    near = total(scratch, near);
    if (me == 0) drifts[field] = (near > 0 ? 2 * sum / near : 2 * centre) << fine->bits;

    for (int i = me; i < fine->nbx * fine->nby; i += GROUP) {
        Pair row = pair_of(i / fine->nbx, coarse->nby), column = pair_of(i % fine->nbx, coarse->nbx);
        int2 down = row.edge ? (int2)(4 * STEP, 0) : row.weights;
        int2 across = row.edge ? row.weights : column.weights;
        int2 corners[4] = {
            from[row.own * coarse->nbx + column.own], from[row.other * coarse->nbx + column.own],
            from[row.own * coarse->nbx + column.other], from[row.other * coarse->nbx + column.other],
        };
        int3 mixed = 0;
        for (int k = 0; k < 4; k++) {
            int weight = (k & 1 ? down.y : down.x) * (k & 2 ? across.y : across.x);
            mixed += weight * (int3)(unpack(corners[k]), corners[k].y);
        }
        // Les poids ont pour somme seize fois le carré du pas ; un vecteur double d'un niveau au suivant.
        mixed >>= 6;
        to[i] = pack(mixed.xy >> (3 - fine->bits), mixed.z >> 4);
    }
}
