// Le trieur et le prédicteur de NNEDI3 (`screen`, `predict`) pour une puce graphique.
//
// Une puce graphique n'est pas un processeur plus rapide, c'est une foule de petits processeurs lents. Chaque
// fil travaille ici comme s'il était seul : le trieur juge quatre pixels, le prédicteur en devine un. Mais la
// puce mène ses fils par rangs, tous du même pas. Ceux d'un rang lisent donc les mêmes poids au même instant,
// et une seule lecture les sert tous.
//
// Les octets rendus sont ceux du code de base. Les additions suivent donc son ordre, et les valeurs
// approchées d'`arith` se refont avec leur erreur. Aucun calcul n'est en `double` : bien des puces n'en ont
// pas.
//
// Celui qui compile fixe la fenêtre du prédicteur (COLUMNS, 8 ou 16, et ROWS, 4 ou 6) ; NETWORKS, un réseau
// ou deux ; BLOCKS, leurs paires de neurones, par blocs de seize ; et MARGIN, les pixels ajoutés de chaque
// côté des lignes.

#pragma OPENCL FP_CONTRACT OFF

// Les inverses, comme le processeur les estime (`rcpps`, `rsqrtps`). Intel et AMD n'y répondent pas de même :
// le processeur nous donne donc la table de ses réponses (`simd::estimate_tables`).
float inverse_estimate(float x, global const uint *estimates) {
    uint bits = as_uint(x) - 0x3f800000u;
    return as_float(estimates[bits >> 11 & 0xfff] - (bits & 0xff800000u));
}

float inverse_root_estimate(float x, global const uint *estimates) {
    uint bits = as_uint(x) - 0x3f800000u;
    return as_float(estimates[4096 + (bits >> 11 & 0x1fff)] - (uint)((int)bits >> 24 << 23));
}

float elliott(float x, global const uint *estimates) {
    float d = fabs(x) + 1.0f, r = inverse_estimate(d, estimates);
    return x * fma(r, fma(-d, r, 1.0f), r);
}

float inverse_root(float x, global const uint *estimates) {
    float r = inverse_root_estimate(x, estimates);
    return (0.5f * r) * fma(-(x * r), r, 3.0f);
}

float exponential(float x) {
    x = fabs(x) < 80.0f ? x : copysign(80.0f, x);
    uint bits = convert_uint_rtz(fma(12102203.0f, x, 1065353216.0f));
    float power = as_float(bits & 0x7f800000u), f = as_float((bits & 0x007fffffu) | 0x3f800000u);
    return power * fma(f, fma(f, fma(f, fma(f, 0.013555747f, -0.00219062f), 0.16661714f), 0.31214672f), 0.509871f);
}

float sum8(float8 v) {
    float4 pairs = v.even + v.odd;
    float2 fours = pairs.even + pairs.odd;
    return fours.even + fours.odd;
}

// Le quotient arrondi au plus proche, celui du processeur. Une puce n'y est pas tenue : la norme lui laisse deux
// unités et demie du dernier chiffre, et bien des puces d'Intel n'en promettent pas davantage. On ajoute donc au
// quotient ce qui lui manque, le reste divisé par b. Le bon est alors celui-là, ou l'un de ses deux voisins :
// celui qui laisse le plus petit reste, et `fma` les donne sans erreur.
float divide(float a, float b) {
    float q = a / b;
    q += fma(-b, q, a) / b;
    float best = q;
    for (int side = -1; side <= 1; side += 2) {
        float next = as_float(as_int(q) + side);
        if (fabs(fma(-b, next, a)) < fabs(fma(-b, best, a))) best = next;
    }
    return best;
}

// Le trieur, et la courbe cubique partout. Il inscrit dans `hard` les pixels qu'il faudra deviner ; counts[0]
// les compte. Dans `lines`, la ligne absente y a pour voisines les lignes y à y + 5, et son pixel x est à la
// colonne MARGIN + x.
kernel void screen(global const uchar *lines, int w, global const float *first, global const float *last,
                   global const uint *estimates, global uchar *out, int pitch, global uint *hard, volatile global uint *counts) {
    int left = get_global_id(0) * 4, y = get_global_id(1);
    if (left >= w) return;
    global const uchar *at = lines + (y + 1) * pitch + MARGIN + left;
    // Quatre pixels se jugent ensemble, d'après seize colonnes de quatre lignes.
    float8 sums[4];
    for (int n = 0; n < 4; n++) sums[n] = 0.0f;
    for (int side = 0; side < 2; side++) for (int row = 0; row < 4; row++) {
        float8 v = convert_float8(vload8(0, at + row * pitch - 6 + 8 * side));
        for (int n = 0; n < 4; n++) sums[n] = fma(vload8(4 * (4 * side + row) + n, first), v, sums[n]);
    }
    float f[4];
    for (int n = 0; n < 4; n++) f[n] = elliott(sum8(sums[n]) + last[20 + n], estimates);
    // Un verdict par pixel.
    float4 v = (vload4(0, last) * f[0] + vload4(1, last) * f[1]) + (vload4(2, last) * f[2] + vload4(3, last) * f[3]) + vload4(4, last);

    int4 inner = convert_int4(vload4(0, at + pitch)) + convert_int4(vload4(0, at + 2 * pitch));
    int4 outer = convert_int4(vload4(0, at)) + convert_int4(vload4(0, at + 3 * pitch));
    vstore4(convert_uchar4_sat_rte(convert_float4(19 * inner - 3 * outer) * 0.03125f), 0, out + y * pitch + left);

    int is_hard[4];
    vstore4(!(v > 0.0f) && left + (int4)(0, 1, 2, 3) < w, 0, is_hard);
    // Une comparaison vraie vaut ici moins un.
    int n = -(is_hard[0] + is_hard[1] + is_hard[2] + is_hard[3]);
    if (n == 0) return;
    uint place = atomic_add(counts, n);
    for (int i = 0; i < 4; i++) if (is_hard[i]) hard[place++] = (uint)y << 16 | (left + i);
}

// La variance d'une fenêtre, dont n est le produit par le carré du nombre de pixels : c'est donc un entier. Le
// code de base la calcule en `double`, avec ses arrondis, puis la serre dans un `float` ; un seul arrondi donne
// le même nombre, pour toutes les fenêtres possibles : on les a toutes essayées (docs/carte-graphique.md). Le
// nombre de pixels est une puissance de deux, ou son triple. Il reste alors à diviser par neuf, en entiers : le
// reste ne sert qu'à dire de quel côté arrondir.
float variance_of(uint n) {
    const uint nine = ROWS == 6 ? 9 : 1, power = (COLUMNS == 16 ? 5 : 4) + (ROWS == 4);
    uint shift = clz(n), v = n << shift, q = v / nine;
    q |= q * nine != v;
    return convert_float(q) * as_float((127 - shift - 2 * power) << 23);
}

// Le prédicteur : un fil par pixel de la liste. On en lance autant qu'il y a de pixels dans l'image, faute de
// savoir d'avance combien elle en compte ; ceux qui sont de trop rentrent aussitôt.
kernel void predict(global const uchar *lines, global const uint *hard, global const uint *counts,
                    global const float *weights, global const float *biases, global const uint *estimates,
                    global uchar *out, int pitch) {
    uint rank = get_global_id(0);
    if (rank >= counts[0]) return;
    int x = hard[rank] & 0xffff, y = hard[rank] >> 16;
    global const uchar *window = lines + (y + 3 - ROWS / 2) * pitch + MARGIN + x + 1 - COLUMNS / 2;

    // La clarté et le contraste de la fenêtre (`Window::new`).
    uint s = 0, s2 = 0;
    for (int i = 0; i < COLUMNS * ROWS; i++) {
        uint v = window[i / COLUMNS * pitch + i % COLUMNS];
        s += v;
        s2 += v * v;
    }
    uint n = COLUMNS * ROWS * s2 - s * s;
    float mean = divide(s, COLUMNS * ROWS), variance = variance_of(n);
    float inverse = inverse_root(variance, estimates), contrast = inverse * variance;
    if (n == 0) inverse = contrast = 0.0f;

    float value = 0.0f;
    for (int network = 0; network < NETWORKS; network++) {
        float8 sums = 0.0f, totals = 0.0f;
        for (int block = network * BLOCKS; block < (network + 1) * BLOCKS; block++) {
            float16 credits = 0.0f, proposals = 0.0f;
            for (int i = 0; i < COLUMNS * ROWS; i++) {
                float16 v = convert_float(window[i / COLUMNS * pitch + i % COLUMNS]);
                global const float *from = weights + (block * COLUMNS * ROWS + i) * 32;
                credits = fma(vload16(0, from), v, credits);
                proposals = fma(vload16(1, from), v, proposals);
            }
            credits = fma((float16)inverse, credits, vload16(2 * block, biases));
            proposals = fma((float16)inverse, proposals, vload16(2 * block + 1, biases));
            float c[16], p[16];
            vstore16(credits, 0, c);
            vstore16(proposals, 0, p);
            for (int k = 0; k < 16; k++) {
                c[k] = exponential(c[k]);
                p[k] = elliott(p[k], estimates);
            }
            credits = vload16(0, c);
            proposals = vload16(0, p);
            // Le processeur mène huit sommes de front (`conclude`).
            sums = fma(credits.hi, proposals.hi, fma(credits.lo, proposals.lo, sums));
            totals = (totals + credits.lo) + credits.hi;
        }
        float total = sum8(totals);
        value += total > 1e-10f ? fma(contrast, divide(sum8(sums) * 5.0f, total), mean) : mean;
    }
    if (NETWORKS == 2) value *= 0.5f;
    out[y * pitch + x] = convert_uchar_sat_rte(value);
}
