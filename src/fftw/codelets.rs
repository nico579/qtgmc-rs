//! Les codelets de FFTW 3.3.10 dont le port se sert. @generated par tools/codelet2rs.py
//!
//! Un codelet est une petite transformée de Fourier, déroulée opération par opération. Aucun
//! n'est écrit à la main : dans FFTW, un programme les produit, qui cherche le calcul le plus
//! court (Matteo Frigo, « A Fast Fourier Transform Compiler », 1999). Il n'y a donc rien à y
//! lire, pas plus que dans la sortie d'un compilateur. L'outil les a traduits de C en Rust mot
//! pour mot, et il explique comment ; les essais de `dct` et de `dft` vérifient que leurs
//! réponses sont celles de FFTW, au bit près.
//!
//! Ne pas modifier ce fichier à la main. Pour le refaire :
//!
//! ```text
//! python -I tools/codelet2rs.py fftw-3.3.10 src/fftw/codelets.rs
//! ```
//!
//! Copyright (c) 2003, 2007-14 Matteo Frigo
//! Copyright (c) 2003, 2007-14 Massachusetts Institute of Technology
//! (GNU GPL, version 2 ou ultérieure)

// L'écriture du C est gardée, pour qu'on puisse comparer : les noms des variables, leurs
// déclarations en tête de bloc, les constantes avec tous leurs chiffres.
#![allow(
    non_snake_case,
    clippy::approx_constant,
    clippy::excessive_precision,
    clippy::needless_late_init,
    clippy::unreadable_literal
)]

use super::complex::*;
use crate::fma::Fma;

/// rdft/scalar/r2r/e10_8.c
pub(super) fn e10_8(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..8], &mut y[..8]);
    const KP765366864: f32 = 0.765366864730179543456919968060797733522689125_f64 as f32;
    const KP1_847759065: f32 = 1.847759065022573512256366378793576573644833252_f64 as f32;
    const KP390180644: f32 = 0.390180644032256535696569736954044481855383236_f64 as f32;
    const KP1_961570560: f32 = 1.961570560806460898252364472268478073947867462_f64 as f32;
    const KP2_000000000: f32 = 2.000000000000000000000000000000000000000000000_f64 as f32;
    const KP1_414213562: f32 = 1.414213562373095048801688724209698078569671875_f64 as f32;
    const KP1_111140466: f32 = 1.111140466039204449485661627897065748749874382_f64 as f32;
    const KP1_662939224: f32 = 1.662939224605090474157576755235811513477121624_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T3: f32; let Tj: f32; let Tf: f32; let Tk: f32; let Ta: f32; let Tn: f32; let Tc: f32; let Tm: f32;
    {
        let T1: f32; let T2: f32; let Td: f32; let Te: f32;
        T1 = x[0];
        T2 = x[7];
        T3 = T1 - T2;
        Tj = T1 + T2;
        Td = x[4];
        Te = x[3];
        Tf = Td - Te;
        Tk = Td + Te;
        {
            let T4: f32; let T5: f32; let T6: f32; let T7: f32; let T8: f32; let T9: f32;
            T4 = x[2];
            T5 = x[5];
            T6 = T4 - T5;
            T7 = x[1];
            T8 = x[6];
            T9 = T7 - T8;
            Ta = KP707106781 * (T6 + T9);
            Tn = T7 + T8;
            Tc = KP707106781 * (T6 - T9);
            Tm = T4 + T5;
        }
    }
    {
        let Tb: f32; let Tg: f32; let Tp: f32; let Tq: f32;
        Tb = T3 - Ta;
        Tg = Tc - Tf;
        y[3] = (KP1_662939224 * Tb) - KP1_111140466 * Tg;
        y[5] = KP1_662939224 * Tg + (KP1_111140466 * Tb);
        Tp = Tj + Tk;
        Tq = Tm + Tn;
        y[4] = KP1_414213562 * (Tp - Tq);
        y[0] = KP2_000000000 * (Tp + Tq);
    }
    {
        let Th: f32; let Ti: f32; let Tl: f32; let To: f32;
        Th = T3 + Ta;
        Ti = Tf + Tc;
        y[1] = (KP1_961570560 * Th) - KP390180644 * Ti;
        y[7] = KP1_961570560 * Ti + (KP390180644 * Th);
        Tl = Tj - Tk;
        To = Tm - Tn;
        y[2] = (KP1_847759065 * Tl) - KP765366864 * To;
        y[6] = KP765366864 * Tl + (KP1_847759065 * To);
    }
}

/// rdft/scalar/r2cf/r2cf_4.c
pub(super) fn r2cf_4(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..4], &mut y[..4]);
    let T1: f32; let T2: f32; let T3: f32; let T4: f32; let T5: f32; let T6: f32;
    T1 = x[0];
    T2 = x[2];
    T3 = T1 + T2;
    T4 = x[1];
    T5 = x[3];
    T6 = T4 + T5;
    y[1] = T1 - T2;
    y[3] = T5 - T4;
    y[2] = T3 - T6;
    y[0] = T3 + T6;
}

/// rdft/scalar/r2cf/r2cf_8.c
pub(super) fn r2cf_8(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..8], &mut y[..8]);
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T3: f32; let T7: f32; let Td: f32; let Tj: f32; let T6: f32; let Tg: f32; let Ta: f32; let Ti: f32;
    {
        let T1: f32; let T2: f32; let Tb: f32; let Tc: f32;
        T1 = x[0];
        T2 = x[4];
        T3 = T1 + T2;
        T7 = T1 - T2;
        Tb = x[7];
        Tc = x[3];
        Td = Tb - Tc;
        Tj = Tb + Tc;
    }
    {
        let T4: f32; let T5: f32; let T8: f32; let T9: f32;
        T4 = x[2];
        T5 = x[6];
        T6 = T4 + T5;
        Tg = T4 - T5;
        T8 = x[1];
        T9 = x[5];
        Ta = T8 - T9;
        Ti = T8 + T9;
    }
    y[2] = T3 - T6;
    y[6] = Tj - Ti;
    {
        let Te: f32; let Tf: f32; let Th: f32; let Tk: f32;
        Te = KP707106781 * (Ta + Td);
        y[3] = T7 - Te;
        y[1] = T7 + Te;
        Tf = KP707106781 * (Td - Ta);
        y[7] = Tf - Tg;
        y[5] = Tg + Tf;
        Th = T3 + T6;
        Tk = Ti + Tj;
        y[4] = Th - Tk;
        y[0] = Th + Tk;
    }
}

/// rdft/scalar/r2cf/r2cf_16.c
pub(super) fn r2cf_16(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..16], &mut y[..16]);
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T3: f32; let T6: f32; let T7: f32; let Tz: f32; let Ti: f32; let Ta: f32; let Td: f32; let Te: f32; let TA: f32; let Th: f32; let Tq: f32; let TV: f32; let TF: f32; let TP: f32; let Tx: f32;
    let TU: f32; let TE: f32; let TM: f32; let Tg: f32; let Tf: f32; let TJ: f32; let TQ: f32;
    {
        let T1: f32; let T2: f32; let T4: f32; let T5: f32;
        T1 = x[0];
        T2 = x[8];
        T3 = T1 + T2;
        T4 = x[4];
        T5 = x[12];
        T6 = T4 + T5;
        T7 = T3 + T6;
        Tz = T1 - T2;
        Ti = T4 - T5;
    }
    {
        let T8: f32; let T9: f32; let Tb: f32; let Tc: f32;
        T8 = x[2];
        T9 = x[10];
        Ta = T8 + T9;
        Tg = T8 - T9;
        Tb = x[14];
        Tc = x[6];
        Td = Tb + Tc;
        Tf = Tb - Tc;
    }
    Te = Ta + Td;
    TA = KP707106781 * (Tg + Tf);
    Th = KP707106781 * (Tf - Tg);
    {
        let Tm: f32; let TN: f32; let Tp: f32; let TO: f32;
        {
            let Tk: f32; let Tl: f32; let Tn: f32; let To: f32;
            Tk = x[15];
            Tl = x[7];
            Tm = Tk - Tl;
            TN = Tk + Tl;
            Tn = x[3];
            To = x[11];
            Tp = Tn - To;
            TO = Tn + To;
        }
        Tq = (KP382683432 * Tm) - KP923879532 * Tp;
        TV = TN + TO;
        TF = KP923879532 * Tm + (KP382683432 * Tp);
        TP = TN - TO;
    }
    {
        let Tt: f32; let TK: f32; let Tw: f32; let TL: f32;
        {
            let Tr: f32; let Ts: f32; let Tu: f32; let Tv: f32;
            Tr = x[1];
            Ts = x[9];
            Tt = Tr - Ts;
            TK = Tr + Ts;
            Tu = x[5];
            Tv = x[13];
            Tw = Tu - Tv;
            TL = Tu + Tv;
        }
        Tx = KP382683432 * Tt + (KP923879532 * Tw);
        TU = TK + TL;
        TE = (KP923879532 * Tt) - KP382683432 * Tw;
        TM = TK - TL;
    }
    y[4] = T7 - Te;
    y[12] = TV - TU;
    {
        let Tj: f32; let Ty: f32; let TD: f32; let TG: f32;
        Tj = Th - Ti;
        Ty = Tq - Tx;
        y[15] = Tj + Ty;
        y[9] = Ty - Tj;
        TD = Tz + TA;
        TG = TE + TF;
        y[7] = TD - TG;
        y[1] = TD + TG;
    }
    {
        let TB: f32; let TC: f32; let TH: f32; let TI: f32;
        TB = Tz - TA;
        TC = Tx + Tq;
        y[5] = TB - TC;
        y[3] = TB + TC;
        TH = Ti + Th;
        TI = TF - TE;
        y[13] = TH + TI;
        y[11] = TI - TH;
    }
    TJ = T3 - T6;
    TQ = KP707106781 * (TM + TP);
    y[6] = TJ - TQ;
    y[2] = TJ + TQ;
    {
        let TR: f32; let TS: f32; let TT: f32; let TW: f32;
        TR = Td - Ta;
        TS = KP707106781 * (TP - TM);
        y[14] = TR + TS;
        y[10] = TS - TR;
        TT = T7 + Te;
        TW = TU + TV;
        y[8] = TT - TW;
        y[0] = TT + TW;
    }
}

/// rdft/scalar/r2cf/r2cf_32.c
pub(super) fn r2cf_32(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..32], &mut y[..32]);
    const KP555570233: f32 = 0.555570233019602224742830813948532874374937191_f64 as f32;
    const KP831469612: f32 = 0.831469612302545237078788377617905756738560812_f64 as f32;
    const KP195090322: f32 = 0.195090322016128267848284868477022240927691618_f64 as f32;
    const KP980785280: f32 = 0.980785280403230449126182236134239036973933731_f64 as f32;
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T7: f32; let T2b: f32; let Tv: f32; let T1l: f32; let Te: f32; let T2o: f32; let Ty: f32; let T1k: f32; let Tt: f32; let T2d: f32; let TF: f32; let T1h: f32; let Tm: f32; let T2c: f32; let TC: f32;
    let T1i: f32; let T1Z: f32; let T22: f32; let T2k: f32; let T2j: f32; let T1e: f32; let T1C: f32; let T19: f32; let T1B: f32; let T1S: f32; let T1V: f32; let T2h: f32; let T2g: f32; let TX: f32; let T1z: f32;
    let TS: f32; let T1y: f32;
    {
        let T1: f32; let T2: f32; let T3: f32; let T4: f32; let T5: f32; let T6: f32;
        T1 = x[0];
        T2 = x[16];
        T3 = T1 + T2;
        T4 = x[8];
        T5 = x[24];
        T6 = T4 + T5;
        T7 = T3 + T6;
        T2b = T3 - T6;
        Tv = T1 - T2;
        T1l = T4 - T5;
    }
    {
        let Ta: f32; let Tw: f32; let Td: f32; let Tx: f32;
        {
            let T8: f32; let T9: f32; let Tb: f32; let Tc: f32;
            T8 = x[4];
            T9 = x[20];
            Ta = T8 + T9;
            Tw = T8 - T9;
            Tb = x[28];
            Tc = x[12];
            Td = Tb + Tc;
            Tx = Tb - Tc;
        }
        Te = Ta + Td;
        T2o = Td - Ta;
        Ty = KP707106781 * (Tw + Tx);
        T1k = KP707106781 * (Tx - Tw);
    }
    {
        let Tp: f32; let TD: f32; let Ts: f32; let TE: f32;
        {
            let Tn: f32; let To: f32; let Tq: f32; let Tr: f32;
            Tn = x[30];
            To = x[14];
            Tp = Tn + To;
            TD = Tn - To;
            Tq = x[6];
            Tr = x[22];
            Ts = Tq + Tr;
            TE = Tq - Tr;
        }
        Tt = Tp + Ts;
        T2d = Tp - Ts;
        TF = KP923879532 * TD + (KP382683432 * TE);
        T1h = (KP382683432 * TD) - KP923879532 * TE;
    }
    {
        let Ti: f32; let TA: f32; let Tl: f32; let TB: f32;
        {
            let Tg: f32; let Th: f32; let Tj: f32; let Tk: f32;
            Tg = x[2];
            Th = x[18];
            Ti = Tg + Th;
            TA = Tg - Th;
            Tj = x[10];
            Tk = x[26];
            Tl = Tj + Tk;
            TB = Tj - Tk;
        }
        Tm = Ti + Tl;
        T2c = Ti - Tl;
        TC = (KP923879532 * TA) - KP382683432 * TB;
        T1i = KP382683432 * TA + (KP923879532 * TB);
    }
    {
        let T11: f32; let T1X: f32; let T1d: f32; let T1Y: f32; let T14: f32; let T20: f32; let T17: f32; let T21: f32; let T1a: f32; let T18: f32;
        {
            let TZ: f32; let T10: f32; let T1b: f32; let T1c: f32;
            TZ = x[31];
            T10 = x[15];
            T11 = TZ - T10;
            T1X = TZ + T10;
            T1b = x[7];
            T1c = x[23];
            T1d = T1b - T1c;
            T1Y = T1b + T1c;
        }
        {
            let T12: f32; let T13: f32; let T15: f32; let T16: f32;
            T12 = x[3];
            T13 = x[19];
            T14 = T12 - T13;
            T20 = T12 + T13;
            T15 = x[27];
            T16 = x[11];
            T17 = T15 - T16;
            T21 = T15 + T16;
        }
        T1Z = T1X + T1Y;
        T22 = T20 + T21;
        T2k = T21 - T20;
        T2j = T1X - T1Y;
        T1a = KP707106781 * (T17 - T14);
        T1e = T1a - T1d;
        T1C = T1d + T1a;
        T18 = KP707106781 * (T14 + T17);
        T19 = T11 + T18;
        T1B = T11 - T18;
    }
    {
        let TK: f32; let T1Q: f32; let TW: f32; let T1R: f32; let TN: f32; let T1T: f32; let TQ: f32; let T1U: f32; let TT: f32; let TR: f32;
        {
            let TI: f32; let TJ: f32; let TU: f32; let TV: f32;
            TI = x[1];
            TJ = x[17];
            TK = TI - TJ;
            T1Q = TI + TJ;
            TU = x[9];
            TV = x[25];
            TW = TU - TV;
            T1R = TU + TV;
        }
        {
            let TL: f32; let TM: f32; let TO: f32; let TP: f32;
            TL = x[5];
            TM = x[21];
            TN = TL - TM;
            T1T = TL + TM;
            TO = x[29];
            TP = x[13];
            TQ = TO - TP;
            T1U = TO + TP;
        }
        T1S = T1Q + T1R;
        T1V = T1T + T1U;
        T2h = T1U - T1T;
        T2g = T1Q - T1R;
        TT = KP707106781 * (TQ - TN);
        TX = TT - TW;
        T1z = TW + TT;
        TR = KP707106781 * (TN + TQ);
        TS = TK + TR;
        T1y = TK - TR;
    }
    {
        let Tf: f32; let Tu: f32; let T27: f32; let T28: f32; let T29: f32; let T2a: f32;
        Tf = T7 + Te;
        Tu = Tm + Tt;
        T27 = Tf + Tu;
        T28 = T1S + T1V;
        T29 = T1Z + T22;
        T2a = T28 + T29;
        y[8] = Tf - Tu;
        y[24] = T29 - T28;
        y[16] = T27 - T2a;
        y[0] = T27 + T2a;
    }
    {
        let T1P: f32; let T25: f32; let T24: f32; let T26: f32; let T1W: f32; let T23: f32;
        T1P = T7 - Te;
        T25 = Tt - Tm;
        T1W = T1S - T1V;
        T23 = T1Z - T22;
        T24 = KP707106781 * (T1W + T23);
        T26 = KP707106781 * (T23 - T1W);
        y[12] = T1P - T24;
        y[20] = T26 - T25;
        y[4] = T1P + T24;
        y[28] = T25 + T26;
    }
    {
        let T2f: f32; let T2v: f32; let T2p: f32; let T2r: f32; let T2m: f32; let T2q: f32; let T2u: f32; let T2w: f32; let T2e: f32; let T2n: f32;
        T2e = KP707106781 * (T2c + T2d);
        T2f = T2b + T2e;
        T2v = T2b - T2e;
        T2n = KP707106781 * (T2d - T2c);
        T2p = T2n - T2o;
        T2r = T2o + T2n;
        {
            let T2i: f32; let T2l: f32; let T2s: f32; let T2t: f32;
            T2i = KP923879532 * T2g + (KP382683432 * T2h);
            T2l = (KP923879532 * T2j) - KP382683432 * T2k;
            T2m = T2i + T2l;
            T2q = T2l - T2i;
            T2s = (KP923879532 * T2h) - KP382683432 * T2g;
            T2t = KP382683432 * T2j + (KP923879532 * T2k);
            T2u = T2s + T2t;
            T2w = T2t - T2s;
        }
        y[14] = T2f - T2m;
        y[18] = T2u - T2r;
        y[2] = T2f + T2m;
        y[30] = T2r + T2u;
        y[26] = T2p + T2q;
        y[6] = T2v + T2w;
        y[22] = T2q - T2p;
        y[10] = T2v - T2w;
    }
    {
        let TH: f32; let T1t: f32; let T1s: f32; let T1u: f32; let T1g: f32; let T1o: f32; let T1n: f32; let T1p: f32;
        {
            let Tz: f32; let TG: f32; let T1q: f32; let T1r: f32;
            Tz = Tv + Ty;
            TG = TC + TF;
            TH = Tz + TG;
            T1t = Tz - TG;
            T1q = (KP980785280 * TX) - KP195090322 * TS;
            T1r = KP195090322 * T19 + (KP980785280 * T1e);
            T1s = T1q + T1r;
            T1u = T1r - T1q;
        }
        {
            let TY: f32; let T1f: f32; let T1j: f32; let T1m: f32;
            TY = KP980785280 * TS + (KP195090322 * TX);
            T1f = (KP980785280 * T19) - KP195090322 * T1e;
            T1g = TY + T1f;
            T1o = T1f - TY;
            T1j = T1h - T1i;
            T1m = T1k - T1l;
            T1n = T1j - T1m;
            T1p = T1m + T1j;
        }
        y[15] = TH - T1g;
        y[17] = T1s - T1p;
        y[1] = TH + T1g;
        y[31] = T1p + T1s;
        y[25] = T1n + T1o;
        y[7] = T1t + T1u;
        y[23] = T1o - T1n;
        y[9] = T1t - T1u;
    }
    {
        let T1x: f32; let T1N: f32; let T1M: f32; let T1O: f32; let T1E: f32; let T1I: f32; let T1H: f32; let T1J: f32;
        {
            let T1v: f32; let T1w: f32; let T1K: f32; let T1L: f32;
            T1v = Tv - Ty;
            T1w = T1i + T1h;
            T1x = T1v + T1w;
            T1N = T1v - T1w;
            T1K = (KP831469612 * T1z) - KP555570233 * T1y;
            T1L = KP555570233 * T1B + (KP831469612 * T1C);
            T1M = T1K + T1L;
            T1O = T1L - T1K;
        }
        {
            let T1A: f32; let T1D: f32; let T1F: f32; let T1G: f32;
            T1A = KP831469612 * T1y + (KP555570233 * T1z);
            T1D = (KP831469612 * T1B) - KP555570233 * T1C;
            T1E = T1A + T1D;
            T1I = T1D - T1A;
            T1F = TF - TC;
            T1G = T1l + T1k;
            T1H = T1F - T1G;
            T1J = T1G + T1F;
        }
        y[13] = T1x - T1E;
        y[19] = T1M - T1J;
        y[3] = T1x + T1E;
        y[29] = T1J + T1M;
        y[27] = T1H + T1I;
        y[5] = T1N + T1O;
        y[21] = T1I - T1H;
        y[11] = T1N - T1O;
    }
}

/// rdft/scalar/r2cf/r2cfII_8.c
pub(super) fn r2cfII_8(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..8], &mut y[..8]);
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T1: f32; let Tj: f32; let T4: f32; let Ti: f32; let T8: f32; let Te: f32; let Tb: f32; let Tf: f32; let T2: f32; let T3: f32;
    T1 = x[0];
    Tj = x[4];
    T2 = x[2];
    T3 = x[6];
    T4 = KP707106781 * (T2 - T3);
    Ti = KP707106781 * (T2 + T3);
    {
        let T6: f32; let T7: f32; let T9: f32; let Ta: f32;
        T6 = x[1];
        T7 = x[5];
        T8 = (KP923879532 * T6) - KP382683432 * T7;
        Te = KP382683432 * T6 + (KP923879532 * T7);
        T9 = x[3];
        Ta = x[7];
        Tb = (KP382683432 * T9) - KP923879532 * Ta;
        Tf = KP923879532 * T9 + (KP382683432 * Ta);
    }
    {
        let T5: f32; let Tc: f32; let Th: f32; let Tk: f32;
        T5 = T1 + T4;
        Tc = T8 + Tb;
        y[3] = T5 - Tc;
        y[0] = T5 + Tc;
        Th = Te + Tf;
        Tk = Ti + Tj;
        y[7] = -(Th + Tk);
        y[4] = Tk - Th;
    }
    {
        let Td: f32; let Tg: f32; let Tl: f32; let Tm: f32;
        Td = T1 - T4;
        Tg = Te - Tf;
        y[2] = Td - Tg;
        y[1] = Td + Tg;
        Tl = Tb - T8;
        Tm = Tj - Ti;
        y[5] = Tl - Tm;
        y[6] = Tl + Tm;
    }
}

/// rdft/scalar/r2cf/r2cfII_16.c
pub(super) fn r2cfII_16(x: &[f32], y: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (x, y) = (&x[..16], &mut y[..16]);
    const KP555570233: f32 = 0.555570233019602224742830813948532874374937191_f64 as f32;
    const KP831469612: f32 = 0.831469612302545237078788377617905756738560812_f64 as f32;
    const KP980785280: f32 = 0.980785280403230449126182236134239036973933731_f64 as f32;
    const KP195090322: f32 = 0.195090322016128267848284868477022240927691618_f64 as f32;
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T5: f32; let T11: f32; let TB: f32; let TV: f32; let Tr: f32; let TK: f32; let Tu: f32; let TJ: f32; let Ti: f32; let TH: f32; let Tl: f32; let TG: f32; let Tc: f32; let T10: f32; let TE: f32;
    let TS: f32;
    {
        let T1: f32; let TU: f32; let T4: f32; let TT: f32; let T2: f32; let T3: f32;
        T1 = x[0];
        TU = x[8];
        T2 = x[4];
        T3 = x[12];
        T4 = KP707106781 * (T2 - T3);
        TT = KP707106781 * (T2 + T3);
        T5 = T1 + T4;
        T11 = TU - TT;
        TB = T1 - T4;
        TV = TT + TU;
    }
    {
        let Tq: f32; let Tt: f32; let Tp: f32; let Ts: f32; let Tn: f32; let To: f32;
        Tq = x[15];
        Tt = x[7];
        Tn = x[3];
        To = x[11];
        Tp = KP707106781 * (Tn - To);
        Ts = KP707106781 * (Tn + To);
        Tr = Tp - Tq;
        TK = Tt - Ts;
        Tu = Ts + Tt;
        TJ = Tp + Tq;
    }
    {
        let Te: f32; let Tk: f32; let Th: f32; let Tj: f32; let Tf: f32; let Tg: f32;
        Te = x[1];
        Tk = x[9];
        Tf = x[5];
        Tg = x[13];
        Th = KP707106781 * (Tf - Tg);
        Tj = KP707106781 * (Tf + Tg);
        Ti = Te + Th;
        TH = Tk - Tj;
        Tl = Tj + Tk;
        TG = Te - Th;
    }
    {
        let T8: f32; let TC: f32; let Tb: f32; let TD: f32;
        {
            let T6: f32; let T7: f32; let T9: f32; let Ta: f32;
            T6 = x[2];
            T7 = x[10];
            T8 = (KP923879532 * T6) - KP382683432 * T7;
            TC = KP382683432 * T6 + (KP923879532 * T7);
            T9 = x[6];
            Ta = x[14];
            Tb = (KP382683432 * T9) - KP923879532 * Ta;
            TD = KP923879532 * T9 + (KP382683432 * Ta);
        }
        Tc = T8 + Tb;
        T10 = Tb - T8;
        TE = TC - TD;
        TS = TC + TD;
    }
    {
        let Td: f32; let TW: f32; let Tw: f32; let TR: f32; let Tm: f32; let Tv: f32;
        Td = T5 - Tc;
        TW = TS + TV;
        Tm = KP195090322 * Ti + (KP980785280 * Tl);
        Tv = (KP195090322 * Tr) - KP980785280 * Tu;
        Tw = Tm + Tv;
        TR = Tv - Tm;
        y[4] = Td - Tw;
        y[8] = TR + TW;
        y[3] = Td + Tw;
        y[15] = TR - TW;
    }
    {
        let Tx: f32; let TY: f32; let TA: f32; let TX: f32; let Ty: f32; let Tz: f32;
        Tx = T5 + Tc;
        TY = TV - TS;
        Ty = (KP980785280 * Ti) - KP195090322 * Tl;
        Tz = KP980785280 * Tr + (KP195090322 * Tu);
        TA = Ty + Tz;
        TX = Tz - Ty;
        y[7] = Tx - TA;
        y[12] = TX + TY;
        y[0] = Tx + TA;
        y[11] = TX - TY;
    }
    {
        let TF: f32; let T12: f32; let TM: f32; let TZ: f32; let TI: f32; let TL: f32;
        TF = TB + TE;
        T12 = T10 - T11;
        TI = KP831469612 * TG + (KP555570233 * TH);
        TL = KP831469612 * TJ + (KP555570233 * TK);
        TM = TI - TL;
        TZ = TI + TL;
        y[6] = TF - TM;
        y[13] = T12 - TZ;
        y[1] = TF + TM;
        y[10] = -(TZ + T12);
    }
    {
        let TN: f32; let T14: f32; let TQ: f32; let T13: f32; let TO: f32; let TP: f32;
        TN = TB - TE;
        T14 = T10 + T11;
        TO = (KP831469612 * TK) - KP555570233 * TJ;
        TP = (KP831469612 * TH) - KP555570233 * TG;
        TQ = TO - TP;
        T13 = TP + TO;
        y[5] = TN - TQ;
        y[14] = T13 + T14;
        y[2] = TN + TQ;
        y[9] = T13 - T14;
    }
}

/// rdft/scalar/r2cf/hf2_8.c
pub(super) fn hf2_8(cr: &mut [f32], ci: &mut [f32], w: &[f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (cr, ci, w) = (&mut cr[..8], &mut ci[..8], &w[..6]);
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T2: f32; let T5: f32; let T3: f32; let T6: f32; let T8: f32; let Tc: f32; let Tg: f32; let Ti: f32; let Tl: f32; let Tm: f32; let Tn: f32; let Tz: f32; let Tp: f32; let Tx: f32;
    {
        let T4: f32; let Tb: f32; let T7: f32; let Ta: f32;
        T2 = w[0];
        T5 = w[1];
        T3 = w[2];
        T6 = w[3];
        T4 = T2 * T3;
        Tb = T5 * T3;
        T7 = T5 * T6;
        Ta = T2 * T6;
        T8 = T4 - T7;
        Tc = Ta + Tb;
        Tg = T4 + T7;
        Ti = Ta - Tb;
        Tl = w[4];
        Tm = w[5];
        Tn = T2 * Tl + (T5 * Tm);
        Tz = (Tg * Tm) - Ti * Tl;
        Tp = (T2 * Tm) - T5 * Tl;
        Tx = Tg * Tl + (Ti * Tm);
    }
    {
        let Tf: f32; let T1j: f32; let TL: f32; let T1d: f32; let TJ: f32; let T16: f32; let TV: f32; let TY: f32; let Ts: f32; let T1i: f32; let TO: f32; let T1a: f32; let TC: f32; let T17: f32; let TQ: f32;
        let TT: f32;
        {
            let T1: f32; let T1c: f32; let Te: f32; let T1b: f32; let T9: f32; let Td: f32;
            T1 = cr[0];
            T1c = ci[0];
            T9 = cr[4];
            Td = ci[4];
            Te = T8 * T9 + (Tc * Td);
            T1b = (T8 * Td) - Tc * T9;
            Tf = T1 + Te;
            T1j = T1c - T1b;
            TL = T1 - Te;
            T1d = T1b + T1c;
        }
        {
            let TF: f32; let TW: f32; let TI: f32; let TX: f32;
            {
                let TD: f32; let TE: f32; let TG: f32; let TH: f32;
                TD = cr[7];
                TE = ci[7];
                TF = Tl * TD + (Tm * TE);
                TW = (Tl * TE) - Tm * TD;
                TG = cr[3];
                TH = ci[3];
                TI = T3 * TG + (T6 * TH);
                TX = (T3 * TH) - T6 * TG;
            }
            TJ = TF + TI;
            T16 = TW + TX;
            TV = TF - TI;
            TY = TW - TX;
        }
        {
            let Tk: f32; let TM: f32; let Tr: f32; let TN: f32;
            {
                let Th: f32; let Tj: f32; let To: f32; let Tq: f32;
                Th = cr[2];
                Tj = ci[2];
                Tk = Tg * Th + (Ti * Tj);
                TM = (Tg * Tj) - Ti * Th;
                To = cr[6];
                Tq = ci[6];
                Tr = Tn * To + (Tp * Tq);
                TN = (Tn * Tq) - Tp * To;
            }
            Ts = Tk + Tr;
            T1i = Tk - Tr;
            TO = TM - TN;
            T1a = TM + TN;
        }
        {
            let Tw: f32; let TR: f32; let TB: f32; let TS: f32;
            {
                let Tu: f32; let Tv: f32; let Ty: f32; let TA: f32;
                Tu = cr[1];
                Tv = ci[1];
                Tw = T2 * Tu + (T5 * Tv);
                TR = (T2 * Tv) - T5 * Tu;
                Ty = cr[5];
                TA = ci[5];
                TB = Tx * Ty + (Tz * TA);
                TS = (Tx * TA) - Tz * Ty;
            }
            TC = Tw + TB;
            T17 = TR + TS;
            TQ = Tw - TB;
            TT = TR - TS;
        }
        {
            let Tt: f32; let TK: f32; let T1f: f32; let T1g: f32;
            Tt = Tf + Ts;
            TK = TC + TJ;
            ci[3] = Tt - TK;
            cr[0] = Tt + TK;
            T1f = TJ - TC;
            T1g = T1d - T1a;
            cr[6] = T1f - T1g;
            ci[5] = T1f + T1g;
            {
                let T11: f32; let T1m: f32; let T14: f32; let T1l: f32; let T12: f32; let T13: f32;
                T11 = TL - TO;
                T1m = T1j - T1i;
                T12 = TQ - TT;
                T13 = TV + TY;
                T14 = KP707106781 * (T12 + T13);
                T1l = KP707106781 * (T13 - T12);
                cr[3] = T11 - T14;
                ci[6] = T1l + T1m;
                ci[0] = T11 + T14;
                cr[5] = T1l - T1m;
            }
        }
        {
            let T19: f32; let T1e: f32; let T15: f32; let T18: f32;
            T19 = T17 + T16;
            T1e = T1a + T1d;
            cr[4] = T19 - T1e;
            ci[7] = T19 + T1e;
            T15 = Tf - Ts;
            T18 = T16 - T17;
            cr[2] = T15 - T18;
            ci[1] = T15 + T18;
            {
                let TP: f32; let T1k: f32; let T10: f32; let T1h: f32; let TU: f32; let TZ: f32;
                TP = TL + TO;
                T1k = T1i + T1j;
                TU = TQ + TT;
                TZ = TV - TY;
                T10 = KP707106781 * (TU + TZ);
                T1h = KP707106781 * (TZ - TU);
                ci[2] = TP - T10;
                ci[4] = T1h + T1k;
                cr[1] = TP + T10;
                cr[7] = T1h - T1k;
            }
        }
    }
}

/// rdft/scalar/r2cf/hf2_16.c
pub(super) fn hf2_16(cr: &mut [f32], ci: &mut [f32], w: &[f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (cr, ci, w) = (&mut cr[..16], &mut ci[..16], &w[..8]);
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T2: f32; let T5: f32; let Tg: f32; let Ti: f32; let Tk: f32; let To: f32; let TE: f32; let TC: f32; let T6: f32; let T3: f32; let T8: f32; let TW: f32; let TJ: f32; let Tt: f32; let TU: f32;
    let Tc: f32; let Tx: f32; let TH: f32; let TN: f32; let TO: f32; let TP: f32; let TR: f32; let T1f: f32; let T1k: f32; let T1b: f32; let T1i: f32; let T1y: f32; let T1H: f32; let T1u: f32; let T1F: f32;
    {
        let T7: f32; let Tv: f32; let Ta: f32; let Ts: f32; let T4: f32; let Tw: f32; let Tb: f32; let Tr: f32;
        {
            let Th: f32; let Tn: f32; let Tj: f32; let Tm: f32;
            T2 = w[0];
            T5 = w[1];
            Tg = w[2];
            Ti = w[3];
            Th = T2 * Tg;
            Tn = T5 * Tg;
            Tj = T5 * Ti;
            Tm = T2 * Ti;
            Tk = Th - Tj;
            To = Tm + Tn;
            TE = Tm - Tn;
            TC = Th + Tj;
            T6 = w[5];
            T7 = T5 * T6;
            Tv = Tg * T6;
            Ta = T2 * T6;
            Ts = Ti * T6;
            T3 = w[4];
            T4 = T2 * T3;
            Tw = Ti * T3;
            Tb = T5 * T3;
            Tr = Tg * T3;
        }
        T8 = T4 + T7;
        TW = Tv - Tw;
        TJ = Ta + Tb;
        Tt = Tr - Ts;
        TU = Tr + Ts;
        Tc = Ta - Tb;
        Tx = Tv + Tw;
        TH = T4 - T7;
        TN = w[6];
        TO = w[7];
        TP = T2 * TN + (T5 * TO);
        TR = (T2 * TO) - T5 * TN;
        {
            let T1d: f32; let T1e: f32; let T19: f32; let T1a: f32;
            T1d = Tk * T6;
            T1e = To * T3;
            T1f = T1d - T1e;
            T1k = T1d + T1e;
            T19 = Tk * T3;
            T1a = To * T6;
            T1b = T19 + T1a;
            T1i = T19 - T1a;
        }
        {
            let T1w: f32; let T1x: f32; let T1s: f32; let T1t: f32;
            T1w = TC * T6;
            T1x = TE * T3;
            T1y = T1w - T1x;
            T1H = T1w + T1x;
            T1s = TC * T3;
            T1t = TE * T6;
            T1u = T1s + T1t;
            T1F = T1s - T1t;
        }
    }
    {
        let Tf: f32; let T3s: f32; let T1N: f32; let T3e: f32; let TA: f32; let T3r: f32; let T1Q: f32; let T3b: f32; let TM: f32; let T2N: f32; let T1W: f32; let T2w: f32; let TZ: f32; let T2M: f32; let T21: f32;
        let T2x: f32; let T1B: f32; let T1K: f32; let T2V: f32; let T2W: f32; let T2X: f32; let T2Y: f32; let T2j: f32; let T2E: f32; let T2o: f32; let T2D: f32; let T18: f32; let T1n: f32; let T2Q: f32; let T2R: f32;
        let T2S: f32; let T2T: f32; let T28: f32; let T2B: f32; let T2d: f32; let T2A: f32;
        {
            let T1: f32; let T3d: f32; let Te: f32; let T3c: f32; let T9: f32; let Td: f32;
            T1 = cr[0];
            T3d = ci[0];
            T9 = cr[8];
            Td = ci[8];
            Te = T8 * T9 + (Tc * Td);
            T3c = (T8 * Td) - Tc * T9;
            Tf = T1 + Te;
            T3s = T3d - T3c;
            T1N = T1 - Te;
            T3e = T3c + T3d;
        }
        {
            let Tq: f32; let T1O: f32; let Tz: f32; let T1P: f32;
            {
                let Tl: f32; let Tp: f32; let Tu: f32; let Ty: f32;
                Tl = cr[4];
                Tp = ci[4];
                Tq = Tk * Tl + (To * Tp);
                T1O = (Tk * Tp) - To * Tl;
                Tu = cr[12];
                Ty = ci[12];
                Tz = Tt * Tu + (Tx * Ty);
                T1P = (Tt * Ty) - Tx * Tu;
            }
            TA = Tq + Tz;
            T3r = Tq - Tz;
            T1Q = T1O - T1P;
            T3b = T1O + T1P;
        }
        {
            let TG: f32; let T1T: f32; let TL: f32; let T1U: f32; let T1S: f32; let T1V: f32;
            {
                let TD: f32; let TF: f32; let TI: f32; let TK: f32;
                TD = cr[2];
                TF = ci[2];
                TG = TC * TD + (TE * TF);
                T1T = (TC * TF) - TE * TD;
                TI = cr[10];
                TK = ci[10];
                TL = TH * TI + (TJ * TK);
                T1U = (TH * TK) - TJ * TI;
            }
            TM = TG + TL;
            T2N = T1T + T1U;
            T1S = TG - TL;
            T1V = T1T - T1U;
            T1W = T1S - T1V;
            T2w = T1S + T1V;
        }
        {
            let TT: f32; let T1Y: f32; let TY: f32; let T1Z: f32; let T1X: f32; let T20: f32;
            {
                let TQ: f32; let TS: f32; let TV: f32; let TX: f32;
                TQ = cr[14];
                TS = ci[14];
                TT = TP * TQ + (TR * TS);
                T1Y = (TP * TS) - TR * TQ;
                TV = cr[6];
                TX = ci[6];
                TY = TU * TV + (TW * TX);
                T1Z = (TU * TX) - TW * TV;
            }
            TZ = TT + TY;
            T2M = T1Y + T1Z;
            T1X = TT - TY;
            T20 = T1Y - T1Z;
            T21 = T1X + T20;
            T2x = T1X - T20;
        }
        {
            let T1r: f32; let T2f: f32; let T1J: f32; let T2m: f32; let T1A: f32; let T2g: f32; let T1E: f32; let T2l: f32;
            {
                let T1p: f32; let T1q: f32; let T1G: f32; let T1I: f32;
                T1p = cr[15];
                T1q = ci[15];
                T1r = TN * T1p + (TO * T1q);
                T2f = (TN * T1q) - TO * T1p;
                T1G = cr[11];
                T1I = ci[11];
                T1J = T1F * T1G + (T1H * T1I);
                T2m = (T1F * T1I) - T1H * T1G;
            }
            {
                let T1v: f32; let T1z: f32; let T1C: f32; let T1D: f32;
                T1v = cr[7];
                T1z = ci[7];
                T1A = T1u * T1v + (T1y * T1z);
                T2g = (T1u * T1z) - T1y * T1v;
                T1C = cr[3];
                T1D = ci[3];
                T1E = Tg * T1C + (Ti * T1D);
                T2l = (Tg * T1D) - Ti * T1C;
            }
            T1B = T1r + T1A;
            T1K = T1E + T1J;
            T2V = T1B - T1K;
            T2W = T2f + T2g;
            T2X = T2l + T2m;
            T2Y = T2W - T2X;
            {
                let T2h: f32; let T2i: f32; let T2k: f32; let T2n: f32;
                T2h = T2f - T2g;
                T2i = T1E - T1J;
                T2j = T2h + T2i;
                T2E = T2h - T2i;
                T2k = T1r - T1A;
                T2n = T2l - T2m;
                T2o = T2k - T2n;
                T2D = T2k + T2n;
            }
        }
        {
            let T14: f32; let T29: f32; let T1m: f32; let T26: f32; let T17: f32; let T2a: f32; let T1h: f32; let T25: f32;
            {
                let T12: f32; let T13: f32; let T1j: f32; let T1l: f32;
                T12 = cr[1];
                T13 = ci[1];
                T14 = T2 * T12 + (T5 * T13);
                T29 = (T2 * T13) - T5 * T12;
                T1j = cr[13];
                T1l = ci[13];
                T1m = T1i * T1j + (T1k * T1l);
                T26 = (T1i * T1l) - T1k * T1j;
            }
            {
                let T15: f32; let T16: f32; let T1c: f32; let T1g: f32;
                T15 = cr[9];
                T16 = ci[9];
                T17 = T3 * T15 + (T6 * T16);
                T2a = (T3 * T16) - T6 * T15;
                T1c = cr[5];
                T1g = ci[5];
                T1h = T1b * T1c + (T1f * T1g);
                T25 = (T1b * T1g) - T1f * T1c;
            }
            T18 = T14 + T17;
            T1n = T1h + T1m;
            T2Q = T18 - T1n;
            T2R = T29 + T2a;
            T2S = T25 + T26;
            T2T = T2R - T2S;
            {
                let T24: f32; let T27: f32; let T2b: f32; let T2c: f32;
                T24 = T14 - T17;
                T27 = T25 - T26;
                T28 = T24 - T27;
                T2B = T24 + T27;
                T2b = T29 - T2a;
                T2c = T1h - T1m;
                T2d = T2b + T2c;
                T2A = T2b - T2c;
            }
        }
        {
            let T23: f32; let T2r: f32; let T3u: f32; let T3w: f32; let T2q: f32; let T3v: f32; let T2u: f32; let T3p: f32;
            {
                let T1R: f32; let T22: f32; let T3q: f32; let T3t: f32;
                T1R = T1N - T1Q;
                T22 = KP707106781 * (T1W + T21);
                T23 = T1R + T22;
                T2r = T1R - T22;
                T3q = KP707106781 * (T2w - T2x);
                T3t = T3r + T3s;
                T3u = T3q + T3t;
                T3w = T3t - T3q;
            }
            {
                let T2e: f32; let T2p: f32; let T2s: f32; let T2t: f32;
                T2e = (KP923879532 * T28) - KP382683432 * T2d;
                T2p = KP382683432 * T2j + (KP923879532 * T2o);
                T2q = T2e + T2p;
                T3v = T2p - T2e;
                T2s = KP923879532 * T2d + (KP382683432 * T28);
                T2t = (KP382683432 * T2o) - KP923879532 * T2j;
                T2u = T2s + T2t;
                T3p = T2t - T2s;
            }
            cr[7] = T23 - T2q;
            cr[11] = T3v - T3w;
            ci[12] = T3v + T3w;
            ci[0] = T23 + T2q;
            ci[4] = T2r - T2u;
            cr[15] = T3p - T3u;
            ci[8] = T3p + T3u;
            cr[3] = T2r + T2u;
        }
        {
            let T11: f32; let T35: f32; let T3g: f32; let T3i: f32; let T1M: f32; let T3h: f32; let T38: f32; let T39: f32;
            {
                let TB: f32; let T10: f32; let T3a: f32; let T3f: f32;
                TB = Tf + TA;
                T10 = TM + TZ;
                T11 = TB + T10;
                T35 = TB - T10;
                T3a = T2N + T2M;
                T3f = T3b + T3e;
                T3g = T3a + T3f;
                T3i = T3f - T3a;
            }
            {
                let T1o: f32; let T1L: f32; let T36: f32; let T37: f32;
                T1o = T18 + T1n;
                T1L = T1B + T1K;
                T1M = T1o + T1L;
                T3h = T1L - T1o;
                T36 = T2W + T2X;
                T37 = T2R + T2S;
                T38 = T36 - T37;
                T39 = T37 + T36;
            }
            ci[7] = T11 - T1M;
            cr[12] = T3h - T3i;
            ci[11] = T3h + T3i;
            cr[0] = T11 + T1M;
            cr[4] = T35 - T38;
            cr[8] = T39 - T3g;
            ci[15] = T39 + T3g;
            ci[3] = T35 + T38;
        }
        {
            let T2z: f32; let T2H: f32; let T3A: f32; let T3C: f32; let T2G: f32; let T3B: f32; let T2K: f32; let T3x: f32;
            {
                let T2v: f32; let T2y: f32; let T3y: f32; let T3z: f32;
                T2v = T1N + T1Q;
                T2y = KP707106781 * (T2w + T2x);
                T2z = T2v + T2y;
                T2H = T2v - T2y;
                T3y = KP707106781 * (T21 - T1W);
                T3z = T3s - T3r;
                T3A = T3y + T3z;
                T3C = T3z - T3y;
            }
            {
                let T2C: f32; let T2F: f32; let T2I: f32; let T2J: f32;
                T2C = KP382683432 * T2A + (KP923879532 * T2B);
                T2F = (KP923879532 * T2D) - KP382683432 * T2E;
                T2G = T2C + T2F;
                T3B = T2F - T2C;
                T2I = (KP382683432 * T2B) - KP923879532 * T2A;
                T2J = KP923879532 * T2E + (KP382683432 * T2D);
                T2K = T2I + T2J;
                T3x = T2J - T2I;
            }
            ci[6] = T2z - T2G;
            cr[13] = T3B - T3C;
            ci[10] = T3B + T3C;
            cr[1] = T2z + T2G;
            cr[5] = T2H - T2K;
            cr[9] = T3x - T3A;
            ci[14] = T3x + T3A;
            ci[2] = T2H + T2K;
        }
        {
            let T2P: f32; let T31: f32; let T3m: f32; let T3o: f32; let T30: f32; let T3j: f32; let T34: f32; let T3n: f32;
            {
                let T2L: f32; let T2O: f32; let T3k: f32; let T3l: f32;
                T2L = Tf - TA;
                T2O = T2M - T2N;
                T2P = T2L - T2O;
                T31 = T2L + T2O;
                T3k = TM - TZ;
                T3l = T3e - T3b;
                T3m = T3k + T3l;
                T3o = T3l - T3k;
            }
            {
                let T2U: f32; let T2Z: f32; let T32: f32; let T33: f32;
                T2U = T2Q + T2T;
                T2Z = T2V - T2Y;
                T30 = KP707106781 * (T2U + T2Z);
                T3j = KP707106781 * (T2Z - T2U);
                T32 = T2Q - T2T;
                T33 = T2V + T2Y;
                T34 = KP707106781 * (T32 + T33);
                T3n = KP707106781 * (T33 - T32);
            }
            ci[5] = T2P - T30;
            cr[10] = T3n - T3o;
            ci[13] = T3n + T3o;
            cr[2] = T2P + T30;
            cr[6] = T31 - T34;
            cr[14] = T3j - T3m;
            ci[9] = T3j + T3m;
            ci[1] = T31 + T34;
        }
    }
}

/// rdft/scalar/r2cb/r2cb_16.c
pub(super) fn r2cb_16(y: &[f32], x: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (y, x) = (&y[..16], &mut x[..16]);
    const KP1_847759065: f32 = 1.847759065022573512256366378793576573644833252_f64 as f32;
    const KP765366864: f32 = 0.765366864730179543456919968060797733522689125_f64 as f32;
    const KP1_414213562: f32 = 1.414213562373095048801688724209698078569671875_f64 as f32;
    const KP2_000000000: f32 = 2.000000000000000000000000000000000000000000000_f64 as f32;
    let T9: f32; let TS: f32; let Tl: f32; let TG: f32; let T6: f32; let TR: f32; let Ti: f32; let TD: f32; let Td: f32; let Tq: f32; let Tg: f32; let Tt: f32; let Tn: f32; let Tu: f32; let TV: f32;
    let TU: f32; let TN: f32; let TK: f32;
    {
        let T7: f32; let T8: f32; let TE: f32; let Tj: f32; let Tk: f32; let TF: f32;
        T7 = y[2];
        T8 = y[6];
        TE = T7 - T8;
        Tj = y[14];
        Tk = y[10];
        TF = Tj + Tk;
        T9 = KP2_000000000 * (T7 + T8);
        TS = KP1_414213562 * (TE + TF);
        Tl = KP2_000000000 * (Tj - Tk);
        TG = KP1_414213562 * (TE - TF);
    }
    {
        let T5: f32; let TC: f32; let T3: f32; let TA: f32;
        {
            let T4: f32; let TB: f32; let T1: f32; let T2: f32;
            T4 = y[4];
            T5 = KP2_000000000 * T4;
            TB = y[12];
            TC = KP2_000000000 * TB;
            T1 = y[0];
            T2 = y[8];
            T3 = T1 + T2;
            TA = T1 - T2;
        }
        T6 = T3 + T5;
        TR = TA + TC;
        Ti = T3 - T5;
        TD = TA - TC;
    }
    {
        let TI: f32; let TM: f32; let TL: f32; let TJ: f32;
        {
            let Tb: f32; let Tc: f32; let To: f32; let Tp: f32;
            Tb = y[1];
            Tc = y[7];
            Td = Tb + Tc;
            TI = Tb - Tc;
            To = y[15];
            Tp = y[9];
            Tq = To - Tp;
            TM = To + Tp;
        }
        {
            let Te: f32; let Tf: f32; let Tr: f32; let Ts: f32;
            Te = y[5];
            Tf = y[3];
            Tg = Te + Tf;
            TL = Te - Tf;
            Tr = y[11];
            Ts = y[13];
            Tt = Tr - Ts;
            TJ = Tr + Ts;
        }
        Tn = Td - Tg;
        Tu = Tq - Tt;
        TV = TM - TL;
        TU = TI + TJ;
        TN = TL + TM;
        TK = TI - TJ;
    }
    {
        let Ta: f32; let Th: f32; let TT: f32; let TW: f32;
        Ta = T6 + T9;
        Th = KP2_000000000 * (Td + Tg);
        x[8] = Ta - Th;
        x[0] = Ta + Th;
        TT = TR - TS;
        TW = (KP765366864 * TU) - KP1_847759065 * TV;
        x[11] = TT - TW;
        x[3] = TT + TW;
    }
    {
        let TX: f32; let TY: f32; let Tm: f32; let Tv: f32;
        TX = TR + TS;
        TY = KP1_847759065 * TU + (KP765366864 * TV);
        x[7] = TX - TY;
        x[15] = TX + TY;
        Tm = Ti - Tl;
        Tv = KP1_414213562 * (Tn - Tu);
        x[10] = Tm - Tv;
        x[2] = Tm + Tv;
    }
    {
        let Tw: f32; let Tx: f32; let TH: f32; let TO: f32;
        Tw = Ti + Tl;
        Tx = KP1_414213562 * (Tn + Tu);
        x[6] = Tw - Tx;
        x[14] = Tw + Tx;
        TH = TD + TG;
        TO = (KP1_847759065 * TK) - KP765366864 * TN;
        x[9] = TH - TO;
        x[1] = TH + TO;
    }
    {
        let TP: f32; let TQ: f32; let Ty: f32; let Tz: f32;
        TP = TD - TG;
        TQ = KP765366864 * TK + (KP1_847759065 * TN);
        x[5] = TP - TQ;
        x[13] = TP + TQ;
        Ty = T6 - T9;
        Tz = KP2_000000000 * (Tt + Tq);
        x[4] = Ty - Tz;
        x[12] = Ty + Tz;
    }
}

/// rdft/scalar/r2cb/r2cb_32.c
pub(super) fn r2cb_32(y: &[f32], x: &mut [f32]) {
    // Une seule vérification de longueur : les accès suivants en sont dispensés.
    let (y, x) = (&y[..32], &mut x[..32]);
    const KP1_662939224: f32 = 1.662939224605090474157576755235811513477121624_f64 as f32;
    const KP1_111140466: f32 = 1.111140466039204449485661627897065748749874382_f64 as f32;
    const KP1_961570560: f32 = 1.961570560806460898252364472268478073947867462_f64 as f32;
    const KP390180644: f32 = 0.390180644032256535696569736954044481855383236_f64 as f32;
    const KP765366864: f32 = 0.765366864730179543456919968060797733522689125_f64 as f32;
    const KP1_847759065: f32 = 1.847759065022573512256366378793576573644833252_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    const KP1_414213562: f32 = 1.414213562373095048801688724209698078569671875_f64 as f32;
    const KP2_000000000: f32 = 2.000000000000000000000000000000000000000000000_f64 as f32;
    let T9: f32; let T2c: f32; let TB: f32; let T1y: f32; let T6: f32; let T2b: f32; let Ty: f32; let T1v: f32; let Th: f32; let T2e: f32; let T2f: f32; let TD: f32; let TK: f32; let T1C: f32; let T1F: f32;
    let T1h: f32; let Tp: f32; let T2i: f32; let T2m: f32; let TN: f32; let T13: f32; let T1K: f32; let T1Y: f32; let T1k: f32; let Tw: f32; let TU: f32; let T1l: f32; let TW: f32; let T1V: f32; let T2j: f32;
    let T1R: f32; let T2l: f32;
    {
        let T7: f32; let T8: f32; let T1w: f32; let Tz: f32; let TA: f32; let T1x: f32;
        T7 = y[4];
        T8 = y[12];
        T1w = T7 - T8;
        Tz = y[28];
        TA = y[20];
        T1x = Tz + TA;
        T9 = KP2_000000000 * (T7 + T8);
        T2c = KP1_414213562 * (T1w + T1x);
        TB = KP2_000000000 * (Tz - TA);
        T1y = KP1_414213562 * (T1w - T1x);
    }
    {
        let T5: f32; let T1u: f32; let T3: f32; let T1s: f32;
        {
            let T4: f32; let T1t: f32; let T1: f32; let T2: f32;
            T4 = y[8];
            T5 = KP2_000000000 * T4;
            T1t = y[24];
            T1u = KP2_000000000 * T1t;
            T1 = y[0];
            T2 = y[16];
            T3 = T1 + T2;
            T1s = T1 - T2;
        }
        T6 = T3 + T5;
        T2b = T1s + T1u;
        Ty = T3 - T5;
        T1v = T1s - T1u;
    }
    {
        let Td: f32; let T1A: f32; let TG: f32; let T1E: f32; let Tg: f32; let T1D: f32; let TJ: f32; let T1B: f32;
        {
            let Tb: f32; let Tc: f32; let TE: f32; let TF: f32;
            Tb = y[2];
            Tc = y[14];
            Td = Tb + Tc;
            T1A = Tb - Tc;
            TE = y[30];
            TF = y[18];
            TG = TE - TF;
            T1E = TE + TF;
        }
        {
            let Te: f32; let Tf: f32; let TH: f32; let TI: f32;
            Te = y[10];
            Tf = y[6];
            Tg = Te + Tf;
            T1D = Te - Tf;
            TH = y[22];
            TI = y[26];
            TJ = TH - TI;
            T1B = TH + TI;
        }
        Th = KP2_000000000 * (Td + Tg);
        T2e = T1A + T1B;
        T2f = T1E - T1D;
        TD = Td - Tg;
        TK = TG - TJ;
        T1C = T1A - T1B;
        T1F = T1D + T1E;
        T1h = KP2_000000000 * (TJ + TG);
    }
    {
        let Tl: f32; let T1I: f32; let TZ: f32; let T1X: f32; let To: f32; let T1W: f32; let T12: f32; let T1J: f32;
        {
            let Tj: f32; let Tk: f32; let TX: f32; let TY: f32;
            Tj = y[1];
            Tk = y[15];
            Tl = Tj + Tk;
            T1I = Tj - Tk;
            TX = y[31];
            TY = y[17];
            TZ = TX - TY;
            T1X = TX + TY;
        }
        {
            let Tm: f32; let Tn: f32; let T10: f32; let T11: f32;
            Tm = y[9];
            Tn = y[7];
            To = Tm + Tn;
            T1W = Tm - Tn;
            T10 = y[23];
            T11 = y[25];
            T12 = T10 - T11;
            T1J = T10 + T11;
        }
        Tp = Tl + To;
        T2i = T1I + T1J;
        T2m = T1X - T1W;
        TN = Tl - To;
        T13 = TZ - T12;
        T1K = T1I - T1J;
        T1Y = T1W + T1X;
        T1k = T12 + TZ;
    }
    {
        let Ts: f32; let T1L: f32; let TT: f32; let T1M: f32; let Tv: f32; let T1O: f32; let TQ: f32; let T1P: f32;
        {
            let Tq: f32; let Tr: f32; let TR: f32; let TS: f32;
            Tq = y[5];
            Tr = y[11];
            Ts = Tq + Tr;
            T1L = Tq - Tr;
            TR = y[27];
            TS = y[21];
            TT = TR - TS;
            T1M = TR + TS;
        }
        {
            let Tt: f32; let Tu: f32; let TO: f32; let TP: f32;
            Tt = y[3];
            Tu = y[13];
            Tv = Tt + Tu;
            T1O = Tt - Tu;
            TO = y[19];
            TP = y[29];
            TQ = TO - TP;
            T1P = TP + TO;
        }
        Tw = Ts + Tv;
        TU = TQ - TT;
        T1l = TT + TQ;
        TW = Ts - Tv;
        {
            let T1T: f32; let T1U: f32; let T1N: f32; let T1Q: f32;
            T1T = T1L + T1M;
            T1U = T1O + T1P;
            T1V = KP707106781 * (T1T - T1U);
            T2j = KP707106781 * (T1T + T1U);
            T1N = T1L - T1M;
            T1Q = T1O - T1P;
            T1R = KP707106781 * (T1N + T1Q);
            T2l = KP707106781 * (T1N - T1Q);
        }
    }
    {
        let Tx: f32; let T1r: f32; let Ti: f32; let T1q: f32; let Ta: f32;
        Tx = KP2_000000000 * (Tp + Tw);
        T1r = KP2_000000000 * (T1l + T1k);
        Ta = T6 + T9;
        Ti = Ta + Th;
        T1q = Ta - Th;
        x[16] = Ti - Tx;
        x[24] = T1q + T1r;
        x[0] = Ti + Tx;
        x[8] = T1q - T1r;
    }
    {
        let T1i: f32; let T1o: f32; let T1n: f32; let T1p: f32; let T1g: f32; let T1j: f32; let T1m: f32;
        T1g = T6 - T9;
        T1i = T1g - T1h;
        T1o = T1g + T1h;
        T1j = Tp - Tw;
        T1m = T1k - T1l;
        T1n = KP1_414213562 * (T1j - T1m);
        T1p = KP1_414213562 * (T1j + T1m);
        x[20] = T1i - T1n;
        x[28] = T1o + T1p;
        x[4] = T1i + T1n;
        x[12] = T1o - T1p;
    }
    {
        let TM: f32; let T16: f32; let T15: f32; let T17: f32;
        {
            let TC: f32; let TL: f32; let TV: f32; let T14: f32;
            TC = Ty - TB;
            TL = KP1_414213562 * (TD - TK);
            TM = TC + TL;
            T16 = TC - TL;
            TV = TN + TU;
            T14 = TW + T13;
            T15 = (KP1_847759065 * TV) - KP765366864 * T14;
            T17 = KP765366864 * TV + (KP1_847759065 * T14);
        }
        x[18] = TM - T15;
        x[26] = T16 + T17;
        x[2] = TM + T15;
        x[10] = T16 - T17;
    }
    {
        let T2t: f32; let T2x: f32; let T2w: f32; let T2y: f32;
        {
            let T2r: f32; let T2s: f32; let T2u: f32; let T2v: f32;
            T2r = T2b + T2c;
            T2s = KP1_847759065 * T2e + (KP765366864 * T2f);
            T2t = T2r - T2s;
            T2x = T2r + T2s;
            T2u = T2i + T2j;
            T2v = T2m - T2l;
            T2w = (KP390180644 * T2u) - KP1_961570560 * T2v;
            T2y = KP1_961570560 * T2u + (KP390180644 * T2v);
        }
        x[23] = T2t - T2w;
        x[31] = T2x + T2y;
        x[7] = T2t + T2w;
        x[15] = T2x - T2y;
    }
    {
        let T1a: f32; let T1e: f32; let T1d: f32; let T1f: f32;
        {
            let T18: f32; let T19: f32; let T1b: f32; let T1c: f32;
            T18 = Ty + TB;
            T19 = KP1_414213562 * (TD + TK);
            T1a = T18 - T19;
            T1e = T18 + T19;
            T1b = TN - TU;
            T1c = T13 - TW;
            T1d = (KP765366864 * T1b) - KP1_847759065 * T1c;
            T1f = KP1_847759065 * T1b + (KP765366864 * T1c);
        }
        x[22] = T1a - T1d;
        x[30] = T1e + T1f;
        x[6] = T1a + T1d;
        x[14] = T1e - T1f;
    }
    {
        let T25: f32; let T29: f32; let T28: f32; let T2a: f32;
        {
            let T23: f32; let T24: f32; let T26: f32; let T27: f32;
            T23 = T1v - T1y;
            T24 = KP765366864 * T1C + (KP1_847759065 * T1F);
            T25 = T23 - T24;
            T29 = T23 + T24;
            T26 = T1K - T1R;
            T27 = T1Y - T1V;
            T28 = (KP1_111140466 * T26) - KP1_662939224 * T27;
            T2a = KP1_662939224 * T26 + (KP1_111140466 * T27);
        }
        x[21] = T25 - T28;
        x[29] = T29 + T2a;
        x[5] = T25 + T28;
        x[13] = T29 - T2a;
    }
    {
        let T2h: f32; let T2p: f32; let T2o: f32; let T2q: f32;
        {
            let T2d: f32; let T2g: f32; let T2k: f32; let T2n: f32;
            T2d = T2b - T2c;
            T2g = (KP765366864 * T2e) - KP1_847759065 * T2f;
            T2h = T2d + T2g;
            T2p = T2d - T2g;
            T2k = T2i - T2j;
            T2n = T2l + T2m;
            T2o = (KP1_662939224 * T2k) - KP1_111140466 * T2n;
            T2q = KP1_111140466 * T2k + (KP1_662939224 * T2n);
        }
        x[19] = T2h - T2o;
        x[27] = T2p + T2q;
        x[3] = T2h + T2o;
        x[11] = T2p - T2q;
    }
    {
        let T1H: f32; let T21: f32; let T20: f32; let T22: f32;
        {
            let T1z: f32; let T1G: f32; let T1S: f32; let T1Z: f32;
            T1z = T1v + T1y;
            T1G = (KP1_847759065 * T1C) - KP765366864 * T1F;
            T1H = T1z + T1G;
            T21 = T1z - T1G;
            T1S = T1K + T1R;
            T1Z = T1V + T1Y;
            T20 = (KP1_961570560 * T1S) - KP390180644 * T1Z;
            T22 = KP390180644 * T1S + (KP1_961570560 * T1Z);
        }
        x[17] = T1H - T20;
        x[25] = T21 + T22;
        x[1] = T1H + T20;
        x[9] = T21 - T22;
    }
}

/// dft/simd/common/n1fv_3.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1fv_3_avx2<F: Fma>(x: &[Complex; 3], y: &mut [Complex; 3]) {
    const KP500000000: f32 = 0.500000000000000000000000000000000000000000000_f64 as f32;
    const KP866025403: f32 = 0.866025403784438646763723170752936183471402627_f64 as f32;
    let T1: Complex; let T4: Complex; let T6: Complex; let T2: Complex; let T3: Complex; let T5: Complex;
    T1 = x[0];
    T2 = x[1];
    T3 = x[2];
    T4 = vadd(T2, T3);
    T6 = vbyi(vmul(splat(KP866025403), vsub(T3, T2)));
    y[0] = vadd(T1, T4);
    T5 = vfnms::<F>(splat(KP500000000), T4, T1);
    y[2] = vsub(T5, T6);
    y[1] = vadd(T5, T6);
}

/// dft/simd/common/n1fv_16.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1fv_16_avx2<F: Fma>(x: &[Complex; 16], y: &mut [Complex; 16]) {
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let Tp: Complex; let T13: Complex; let Tu: Complex; let TN: Complex; let Tm_a: Complex; let Tm_b: Complex; let T14: Complex; let Tv_a: Complex; let Tv_b: Complex; let TY: Complex; let T7: Complex; let T17: Complex; let Ty: Complex; let TT: Complex; let Te: Complex; let T16: Complex; let Tx: Complex;
    let TQ: Complex;
    {
        let Tn: Complex; let To: Complex; let TM: Complex; let Ts: Complex; let Tt: Complex; let TL: Complex;
        Tn = x[4];
        To = x[12];
        TM = vadd(Tn, To);
        Ts = x[0];
        Tt = x[8];
        TL = vadd(Ts, Tt);
        Tp = vsub(Tn, To);
        T13 = vadd(TL, TM);
        Tu = vsub(Ts, Tt);
        TN = vsub(TL, TM);
    }
    {
        let Ti: Complex; let TW: Complex; let Tl: Complex; let TX: Complex;
        {
            let Tg: Complex; let Th: Complex; let Tj: Complex; let Tk: Complex;
            Tg = x[14];
            Th = x[6];
            Ti = vsub(Tg, Th);
            TW = vadd(Tg, Th);
            Tj = x[2];
            Tk = x[10];
            Tl = vsub(Tj, Tk);
            TX = vadd(Tj, Tk);
        }
        Tm_a = splat(KP707106781);
        Tm_b = vsub(Ti, Tl);
        T14 = vadd(TX, TW);
        Tv_a = splat(KP707106781);
        Tv_b = vadd(Tl, Ti);
        TY = vsub(TW, TX);
    }
    {
        let T3: Complex; let TR: Complex; let T6: Complex; let TS: Complex;
        {
            let T1: Complex; let T2: Complex; let T4: Complex; let T5: Complex;
            T1 = x[15];
            T2 = x[7];
            T3 = vsub(T1, T2);
            TR = vadd(T1, T2);
            T4 = x[3];
            T5 = x[11];
            T6 = vsub(T4, T5);
            TS = vadd(T4, T5);
        }
        T7 = vfnms::<F>(splat(KP923879532), T6, vmul(splat(KP382683432), T3));
        T17 = vadd(TR, TS);
        Ty = vfma::<F>(splat(KP923879532), T3, vmul(splat(KP382683432), T6));
        TT = vsub(TR, TS);
    }
    {
        let Ta: Complex; let TO: Complex; let Td: Complex; let TP: Complex;
        {
            let T8: Complex; let T9: Complex; let Tb: Complex; let Tc: Complex;
            T8 = x[1];
            T9 = x[9];
            Ta = vsub(T8, T9);
            TO = vadd(T8, T9);
            Tb = x[5];
            Tc = x[13];
            Td = vsub(Tb, Tc);
            TP = vadd(Tb, Tc);
        }
        Te = vfma::<F>(splat(KP382683432), Ta, vmul(splat(KP923879532), Td));
        T16 = vadd(TO, TP);
        Tx = vfnms::<F>(splat(KP382683432), Td, vmul(splat(KP923879532), Ta));
        TQ = vsub(TO, TP);
    }
    {
        let T15: Complex; let T18: Complex; let T19: Complex; let T1a: Complex;
        T15 = vadd(T13, T14);
        T18 = vadd(T16, T17);
        y[8] = vsub(T15, T18);
        y[0] = vadd(T15, T18);
        T19 = vsub(T13, T14);
        T1a = vbyi(vsub(T17, T16));
        y[12] = vsub(T19, T1a);
        y[4] = vadd(T19, T1a);
    }
    {
        let TV: Complex; let T11: Complex; let T10: Complex; let T12: Complex; let TU_a: Complex; let TU_b: Complex; let TZ_a: Complex; let TZ_b: Complex;
        TU_a = splat(KP707106781);
        TU_b = vadd(TQ, TT);
        TV = vfma::<F>(TU_a, TU_b, TN);
        T11 = vfnms::<F>(TU_a, TU_b, TN);
        TZ_a = splat(KP707106781);
        TZ_b = vsub(TT, TQ);
        T10 = vbyi(vfma::<F>(TZ_a, TZ_b, TY));
        T12 = vbyi(vfms::<F>(TZ_a, TZ_b, TY));
        y[14] = vsub(TV, T10);
        y[6] = vadd(T11, T12);
        y[2] = vadd(TV, T10);
        y[10] = vsub(T11, T12);
    }
    {
        let Tr: Complex; let TB: Complex; let TA: Complex; let TC: Complex;
        {
            let Tf: Complex; let Tq: Complex; let Tw: Complex; let Tz: Complex;
            Tf = vsub(T7, Te);
            Tq = vfms::<F>(Tm_a, Tm_b, Tp);
            Tr = vbyi(vsub(Tf, Tq));
            TB = vbyi(vadd(Tq, Tf));
            Tw = vfma::<F>(Tv_a, Tv_b, Tu);
            Tz = vadd(Tx, Ty);
            TA = vsub(Tw, Tz);
            TC = vadd(Tw, Tz);
        }
        y[7] = vadd(Tr, TA);
        y[15] = vsub(TC, TB);
        y[9] = vsub(TA, Tr);
        y[1] = vadd(TB, TC);
    }
    {
        let TF: Complex; let TJ: Complex; let TI: Complex; let TK: Complex;
        {
            let TD: Complex; let TE: Complex; let TG: Complex; let TH: Complex;
            TD = vfnms::<F>(Tv_a, Tv_b, Tu);
            TE = vadd(Te, T7);
            TF = vadd(TD, TE);
            TJ = vsub(TD, TE);
            TG = vfma::<F>(Tm_a, Tm_b, Tp);
            TH = vsub(Ty, Tx);
            TI = vbyi(vadd(TG, TH));
            TK = vbyi(vsub(TH, TG));
        }
        y[13] = vsub(TF, TI);
        y[5] = vadd(TJ, TK);
        y[3] = vadd(TF, TI);
        y[11] = vsub(TJ, TK);
    }
}

/// dft/simd/common/n1fv_32.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1fv_32_avx2<F: Fma>(x: &[Complex; 32], y: &mut [Complex; 32]) {
    const KP195090322: f32 = 0.195090322016128267848284868477022240927691618_f64 as f32;
    const KP980785280: f32 = 0.980785280403230449126182236134239036973933731_f64 as f32;
    const KP555570233: f32 = 0.555570233019602224742830813948532874374937191_f64 as f32;
    const KP831469612: f32 = 0.831469612302545237078788377617905756738560812_f64 as f32;
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T1T: Complex; let T1W: Complex; let T2K: Complex; let T2x: Complex; let T16: Complex; let T1A: Complex; let Tb: Complex; let T1p: Complex; let TT: Complex; let T1v: Complex; let TY: Complex; let T1w: Complex; let T27: Complex; let T2a: Complex; let T2b: Complex;
    let T2H: Complex; let T2O: Complex; let TC: Complex; let T1s: Complex; let TH: Complex; let T1t: Complex; let T20: Complex; let T23: Complex; let T24: Complex; let T2E: Complex; let T2N: Complex; let T2g: Complex; let T2j: Complex; let Tq: Complex; let T1B: Complex;
    let T19: Complex; let T1q: Complex; let T2A_a: Complex; let T2A_b: Complex; let T2L_a: Complex; let T2L_b: Complex;
    {
        let T3: Complex; let T1R: Complex; let T15: Complex; let T1S: Complex; let T6: Complex; let T1U: Complex; let T9: Complex; let T1V: Complex; let T12_a: Complex; let T12_b: Complex; let Ta_a: Complex; let Ta_b: Complex;
        {
            let T1: Complex; let T2: Complex; let T13: Complex; let T14: Complex;
            T1 = x[0];
            T2 = x[16];
            T3 = vsub(T1, T2);
            T1R = vadd(T1, T2);
            T13 = x[8];
            T14 = x[24];
            T15 = vsub(T13, T14);
            T1S = vadd(T13, T14);
        }
        {
            let T4: Complex; let T5: Complex; let T7: Complex; let T8: Complex;
            T4 = x[4];
            T5 = x[20];
            T6 = vsub(T4, T5);
            T1U = vadd(T4, T5);
            T7 = x[28];
            T8 = x[12];
            T9 = vsub(T7, T8);
            T1V = vadd(T7, T8);
        }
        T1T = vadd(T1R, T1S);
        T1W = vadd(T1U, T1V);
        T2K = vsub(T1V, T1U);
        T2x = vsub(T1R, T1S);
        T12_a = splat(KP707106781);
        T12_b = vsub(T9, T6);
        T16 = vfms::<F>(T12_a, T12_b, T15);
        T1A = vfma::<F>(T12_a, T12_b, T15);
        Ta_a = splat(KP707106781);
        Ta_b = vadd(T6, T9);
        Tb = vfma::<F>(Ta_a, Ta_b, T3);
        T1p = vfnms::<F>(Ta_a, Ta_b, T3);
    }
    {
        let TL: Complex; let T25: Complex; let TX: Complex; let T26: Complex; let TO: Complex; let T28: Complex; let TR: Complex; let T29: Complex;
        {
            let TJ: Complex; let TK: Complex; let TV: Complex; let TW: Complex;
            TJ = x[31];
            TK = x[15];
            TL = vsub(TJ, TK);
            T25 = vadd(TJ, TK);
            TV = x[7];
            TW = x[23];
            TX = vsub(TV, TW);
            T26 = vadd(TV, TW);
        }
        {
            let TM: Complex; let TN: Complex; let TP: Complex; let TQ: Complex;
            TM = x[3];
            TN = x[19];
            TO = vsub(TM, TN);
            T28 = vadd(TM, TN);
            TP = x[27];
            TQ = x[11];
            TR = vsub(TP, TQ);
            T29 = vadd(TP, TQ);
        }
        {
            let TS_a: Complex; let TS_b: Complex; let TU_a: Complex; let TU_b: Complex; let T2F: Complex; let T2G: Complex;
            TS_a = splat(KP707106781);
            TS_b = vadd(TO, TR);
            TT = vfma::<F>(TS_a, TS_b, TL);
            T1v = vfnms::<F>(TS_a, TS_b, TL);
            TU_a = splat(KP707106781);
            TU_b = vsub(TR, TO);
            TY = vfms::<F>(TU_a, TU_b, TX);
            T1w = vfma::<F>(TU_a, TU_b, TX);
            T27 = vadd(T25, T26);
            T2a = vadd(T28, T29);
            T2b = vsub(T27, T2a);
            T2F = vsub(T25, T26);
            T2G = vsub(T29, T28);
            T2H = vfnms::<F>(splat(KP382683432), T2G, vmul(splat(KP923879532), T2F));
            T2O = vfma::<F>(splat(KP382683432), T2F, vmul(splat(KP923879532), T2G));
        }
    }
    {
        let Tu: Complex; let T1Y: Complex; let TG: Complex; let T1Z: Complex; let Tx: Complex; let T21: Complex; let TA: Complex; let T22: Complex;
        {
            let Ts: Complex; let Tt: Complex; let TE: Complex; let TF: Complex;
            Ts = x[1];
            Tt = x[17];
            Tu = vsub(Ts, Tt);
            T1Y = vadd(Ts, Tt);
            TE = x[9];
            TF = x[25];
            TG = vsub(TE, TF);
            T1Z = vadd(TE, TF);
        }
        {
            let Tv: Complex; let Tw: Complex; let Ty: Complex; let Tz: Complex;
            Tv = x[5];
            Tw = x[21];
            Tx = vsub(Tv, Tw);
            T21 = vadd(Tv, Tw);
            Ty = x[29];
            Tz = x[13];
            TA = vsub(Ty, Tz);
            T22 = vadd(Ty, Tz);
        }
        {
            let TB_a: Complex; let TB_b: Complex; let TD_a: Complex; let TD_b: Complex; let T2C: Complex; let T2D: Complex;
            TB_a = splat(KP707106781);
            TB_b = vadd(Tx, TA);
            TC = vfma::<F>(TB_a, TB_b, Tu);
            T1s = vfnms::<F>(TB_a, TB_b, Tu);
            TD_a = splat(KP707106781);
            TD_b = vsub(TA, Tx);
            TH = vfms::<F>(TD_a, TD_b, TG);
            T1t = vfma::<F>(TD_a, TD_b, TG);
            T20 = vadd(T1Y, T1Z);
            T23 = vadd(T21, T22);
            T24 = vsub(T20, T23);
            T2C = vsub(T1Y, T1Z);
            T2D = vsub(T22, T21);
            T2E = vfma::<F>(splat(KP923879532), T2C, vmul(splat(KP382683432), T2D));
            T2N = vfnms::<F>(splat(KP382683432), T2C, vmul(splat(KP923879532), T2D));
        }
    }
    {
        let Te: Complex; let T2h: Complex; let To: Complex; let T2f: Complex; let Th: Complex; let T2i: Complex; let Tl: Complex; let T2e: Complex; let Ti: Complex; let Tp: Complex;
        {
            let Tc: Complex; let Td: Complex; let Tm: Complex; let Tn: Complex;
            Tc = x[2];
            Td = x[18];
            Te = vsub(Tc, Td);
            T2h = vadd(Tc, Td);
            Tm = x[6];
            Tn = x[22];
            To = vsub(Tm, Tn);
            T2f = vadd(Tm, Tn);
        }
        {
            let Tf: Complex; let Tg: Complex; let Tj: Complex; let Tk: Complex;
            Tf = x[10];
            Tg = x[26];
            Th = vsub(Tf, Tg);
            T2i = vadd(Tf, Tg);
            Tj = x[30];
            Tk = x[14];
            Tl = vsub(Tj, Tk);
            T2e = vadd(Tj, Tk);
        }
        T2g = vadd(T2e, T2f);
        T2j = vadd(T2h, T2i);
        Ti = vfnms::<F>(splat(KP382683432), Th, vmul(splat(KP923879532), Te));
        Tp = vfma::<F>(splat(KP923879532), Tl, vmul(splat(KP382683432), To));
        Tq = vadd(Ti, Tp);
        T1B = vsub(Tp, Ti);
        {
            let T17: Complex; let T18: Complex; let T2y: Complex; let T2z: Complex;
            T17 = vfnms::<F>(splat(KP923879532), To, vmul(splat(KP382683432), Tl));
            T18 = vfma::<F>(splat(KP382683432), Te, vmul(splat(KP923879532), Th));
            T19 = vsub(T17, T18);
            T1q = vadd(T18, T17);
            T2y = vsub(T2h, T2i);
            T2z = vsub(T2e, T2f);
            T2A_a = splat(KP707106781);
            T2A_b = vadd(T2y, T2z);
            T2L_a = splat(KP707106781);
            T2L_b = vsub(T2z, T2y);
        }
    }
    {
        let T2d: Complex; let T2n: Complex; let T2m: Complex; let T2o: Complex;
        {
            let T1X: Complex; let T2c_a: Complex; let T2c_b: Complex; let T2k: Complex; let T2l_a: Complex; let T2l_b: Complex;
            T1X = vsub(T1T, T1W);
            T2c_a = splat(KP707106781);
            T2c_b = vadd(T24, T2b);
            T2d = vfma::<F>(T2c_a, T2c_b, T1X);
            T2n = vfnms::<F>(T2c_a, T2c_b, T1X);
            T2k = vsub(T2g, T2j);
            T2l_a = splat(KP707106781);
            T2l_b = vsub(T2b, T24);
            T2m = vbyi(vfma::<F>(T2l_a, T2l_b, T2k));
            T2o = vbyi(vfms::<F>(T2l_a, T2l_b, T2k));
        }
        y[28] = vsub(T2d, T2m);
        y[12] = vadd(T2n, T2o);
        y[4] = vadd(T2d, T2m);
        y[20] = vsub(T2n, T2o);
    }
    {
        let T2r: Complex; let T2v: Complex; let T2u: Complex; let T2w: Complex;
        {
            let T2p: Complex; let T2q: Complex; let T2s: Complex; let T2t: Complex;
            T2p = vadd(T1T, T1W);
            T2q = vadd(T2j, T2g);
            T2r = vadd(T2p, T2q);
            T2v = vsub(T2p, T2q);
            T2s = vadd(T20, T23);
            T2t = vadd(T27, T2a);
            T2u = vadd(T2s, T2t);
            T2w = vbyi(vsub(T2t, T2s));
        }
        y[16] = vsub(T2r, T2u);
        y[8] = vadd(T2v, T2w);
        y[0] = vadd(T2r, T2u);
        y[24] = vsub(T2v, T2w);
    }
    {
        let T2V: Complex; let T2Z: Complex; let T2Y: Complex; let T30: Complex;
        {
            let T2T: Complex; let T2U: Complex; let T2W: Complex; let T2X: Complex;
            T2T = vsub(T2H, T2E);
            T2U = vfms::<F>(T2L_a, T2L_b, T2K);
            T2V = vbyi(vsub(T2T, T2U));
            T2Z = vbyi(vadd(T2U, T2T));
            T2W = vfnms::<F>(T2A_a, T2A_b, T2x);
            T2X = vsub(T2O, T2N);
            T2Y = vsub(T2W, T2X);
            T30 = vadd(T2W, T2X);
        }
        y[10] = vadd(T2V, T2Y);
        y[26] = vsub(T30, T2Z);
        y[22] = vsub(T2Y, T2V);
        y[6] = vadd(T2Z, T30);
    }
    {
        let T2J: Complex; let T2R: Complex; let T2Q: Complex; let T2S: Complex;
        {
            let T2B: Complex; let T2I: Complex; let T2M: Complex; let T2P: Complex;
            T2B = vfma::<F>(T2A_a, T2A_b, T2x);
            T2I = vadd(T2E, T2H);
            T2J = vadd(T2B, T2I);
            T2R = vsub(T2B, T2I);
            T2M = vfma::<F>(T2L_a, T2L_b, T2K);
            T2P = vadd(T2N, T2O);
            T2Q = vbyi(vadd(T2M, T2P));
            T2S = vbyi(vsub(T2P, T2M));
        }
        y[30] = vsub(T2J, T2Q);
        y[14] = vadd(T2R, T2S);
        y[2] = vadd(T2J, T2Q);
        y[18] = vsub(T2R, T2S);
    }
    {
        let T1r: Complex; let T1C: Complex; let T1M: Complex; let T1K: Complex; let T1F: Complex; let T1N: Complex; let T1y: Complex; let T1J: Complex;
        T1r = vadd(T1p, T1q);
        T1C = vadd(T1A, T1B);
        T1M = vsub(T1p, T1q);
        T1K = vsub(T1B, T1A);
        {
            let T1D: Complex; let T1E: Complex; let T1u: Complex; let T1x: Complex;
            T1D = vfnms::<F>(splat(KP555570233), T1s, vmul(splat(KP831469612), T1t));
            T1E = vfma::<F>(splat(KP555570233), T1v, vmul(splat(KP831469612), T1w));
            T1F = vadd(T1D, T1E);
            T1N = vsub(T1E, T1D);
            T1u = vfma::<F>(splat(KP831469612), T1s, vmul(splat(KP555570233), T1t));
            T1x = vfnms::<F>(splat(KP555570233), T1w, vmul(splat(KP831469612), T1v));
            T1y = vadd(T1u, T1x);
            T1J = vsub(T1x, T1u);
        }
        {
            let T1z: Complex; let T1G: Complex; let T1P: Complex; let T1Q: Complex;
            T1z = vadd(T1r, T1y);
            T1G = vbyi(vadd(T1C, T1F));
            y[29] = vsub(T1z, T1G);
            y[3] = vadd(T1z, T1G);
            T1P = vbyi(vadd(T1K, T1J));
            T1Q = vadd(T1M, T1N);
            y[5] = vadd(T1P, T1Q);
            y[27] = vsub(T1Q, T1P);
        }
        {
            let T1H: Complex; let T1I: Complex; let T1L: Complex; let T1O: Complex;
            T1H = vsub(T1r, T1y);
            T1I = vbyi(vsub(T1F, T1C));
            y[19] = vsub(T1H, T1I);
            y[13] = vadd(T1H, T1I);
            T1L = vbyi(vsub(T1J, T1K));
            T1O = vsub(T1M, T1N);
            y[11] = vadd(T1L, T1O);
            y[21] = vsub(T1O, T1L);
        }
    }
    {
        let Tr: Complex; let T1a: Complex; let T1k: Complex; let T1i: Complex; let T1d: Complex; let T1l: Complex; let T10: Complex; let T1h: Complex;
        Tr = vadd(Tb, Tq);
        T1a = vadd(T16, T19);
        T1k = vsub(Tb, Tq);
        T1i = vsub(T19, T16);
        {
            let T1b: Complex; let T1c: Complex; let TI: Complex; let TZ: Complex;
            T1b = vfnms::<F>(splat(KP195090322), TC, vmul(splat(KP980785280), TH));
            T1c = vfma::<F>(splat(KP195090322), TT, vmul(splat(KP980785280), TY));
            T1d = vadd(T1b, T1c);
            T1l = vsub(T1c, T1b);
            TI = vfma::<F>(splat(KP980785280), TC, vmul(splat(KP195090322), TH));
            TZ = vfnms::<F>(splat(KP195090322), TY, vmul(splat(KP980785280), TT));
            T10 = vadd(TI, TZ);
            T1h = vsub(TZ, TI);
        }
        {
            let T11: Complex; let T1e: Complex; let T1n: Complex; let T1o: Complex;
            T11 = vadd(Tr, T10);
            T1e = vbyi(vadd(T1a, T1d));
            y[31] = vsub(T11, T1e);
            y[1] = vadd(T11, T1e);
            T1n = vbyi(vadd(T1i, T1h));
            T1o = vadd(T1k, T1l);
            y[7] = vadd(T1n, T1o);
            y[25] = vsub(T1o, T1n);
        }
        {
            let T1f: Complex; let T1g: Complex; let T1j: Complex; let T1m: Complex;
            T1f = vsub(Tr, T10);
            T1g = vbyi(vsub(T1d, T1a));
            y[17] = vsub(T1f, T1g);
            y[15] = vadd(T1f, T1g);
            T1j = vbyi(vsub(T1h, T1i));
            T1m = vsub(T1k, T1l);
            y[9] = vadd(T1j, T1m);
            y[23] = vsub(T1m, T1j);
        }
    }
}

/// dft/simd/common/n1bv_3.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1bv_3_avx2<F: Fma>(x: &[Complex; 3], y: &mut [Complex; 3]) {
    const KP500000000: f32 = 0.500000000000000000000000000000000000000000000_f64 as f32;
    const KP866025403: f32 = 0.866025403784438646763723170752936183471402627_f64 as f32;
    let T4: Complex; let T3: Complex; let T5: Complex; let T1: Complex; let T2: Complex; let T6: Complex;
    T4 = x[0];
    T1 = x[1];
    T2 = x[2];
    T3 = vbyi(vmul(splat(KP866025403), vsub(T1, T2)));
    T5 = vadd(T1, T2);
    y[0] = vadd(T4, T5);
    T6 = vfnms::<F>(splat(KP500000000), T5, T4);
    y[1] = vadd(T3, T6);
    y[2] = vsub(T6, T3);
}

/// dft/simd/common/n1bv_5.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1bv_5_avx2<F: Fma>(x: &[Complex; 5], y: &mut [Complex; 5]) {
    const KP250000000: f32 = 0.250000000000000000000000000000000000000000000_f64 as f32;
    const KP587785252: f32 = 0.587785252292473129168705954639072768597652438_f64 as f32;
    const KP951056516: f32 = 0.951056516295153572116439333379382143405698634_f64 as f32;
    const KP559016994: f32 = 0.559016994374947424102293417182819058860154590_f64 as f32;
    let Tb: Complex; let T3: Complex; let Tc: Complex; let T6: Complex; let Ta_a: Complex; let Ta_b: Complex;
    Tb = x[0];
    {
        let T1: Complex; let T2: Complex; let T8: Complex; let T4: Complex; let T5: Complex; let T9: Complex;
        T1 = x[1];
        T2 = x[4];
        T8 = vadd(T1, T2);
        T4 = x[2];
        T5 = x[3];
        T9 = vadd(T4, T5);
        T3 = vsub(T1, T2);
        Tc = vadd(T8, T9);
        T6 = vsub(T4, T5);
        Ta_a = splat(KP559016994);
        Ta_b = vsub(T8, T9);
    }
    y[0] = vadd(Tb, Tc);
    {
        let T7: Complex; let Tf: Complex; let Te: Complex; let Tg: Complex; let Td: Complex;
        T7 = vbyi(vfma::<F>(splat(KP951056516), T3, vmul(splat(KP587785252), T6)));
        Tf = vbyi(vfnms::<F>(splat(KP951056516), T6, vmul(splat(KP587785252), T3)));
        Td = vfnms::<F>(splat(KP250000000), Tc, Tb);
        Te = vfma::<F>(Ta_a, Ta_b, Td);
        Tg = vfnms::<F>(Ta_a, Ta_b, Td);
        y[1] = vadd(T7, Te);
        y[3] = vsub(Tg, Tf);
        y[4] = vsub(Te, T7);
        y[2] = vadd(Tf, Tg);
    }
}

/// dft/simd/common/n1bv_16.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1bv_16_avx2<F: Fma>(x: &[Complex; 16], y: &mut [Complex; 16]) {
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let Tp: Complex; let T13: Complex; let Tu: Complex; let TY: Complex; let Tm_a: Complex; let Tm_b: Complex; let T14: Complex; let Tv_a: Complex; let Tv_b: Complex; let TU: Complex; let T7: Complex; let T16: Complex; let Tx: Complex; let TN: Complex; let Te: Complex; let T17: Complex; let Ty: Complex;
    let TQ: Complex;
    {
        let Tn: Complex; let To: Complex; let TX: Complex; let Ts: Complex; let Tt: Complex; let TW: Complex;
        Tn = x[4];
        To = x[12];
        TX = vadd(Tn, To);
        Ts = x[0];
        Tt = x[8];
        TW = vadd(Ts, Tt);
        Tp = vsub(Tn, To);
        T13 = vadd(TW, TX);
        Tu = vsub(Ts, Tt);
        TY = vsub(TW, TX);
    }
    {
        let Ti: Complex; let TS: Complex; let Tl: Complex; let TT: Complex;
        {
            let Tg: Complex; let Th: Complex; let Tj: Complex; let Tk: Complex;
            Tg = x[2];
            Th = x[10];
            Ti = vsub(Tg, Th);
            TS = vadd(Tg, Th);
            Tj = x[14];
            Tk = x[6];
            Tl = vsub(Tj, Tk);
            TT = vadd(Tj, Tk);
        }
        Tm_a = splat(KP707106781);
        Tm_b = vsub(Ti, Tl);
        T14 = vadd(TS, TT);
        Tv_a = splat(KP707106781);
        Tv_b = vadd(Ti, Tl);
        TU = vsub(TS, TT);
    }
    {
        let T3: Complex; let TL: Complex; let T6: Complex; let TM: Complex;
        {
            let T1: Complex; let T2: Complex; let T4: Complex; let T5: Complex;
            T1 = x[1];
            T2 = x[9];
            T3 = vsub(T1, T2);
            TL = vadd(T1, T2);
            T4 = x[5];
            T5 = x[13];
            T6 = vsub(T4, T5);
            TM = vadd(T4, T5);
        }
        T7 = vfnms::<F>(splat(KP382683432), T6, vmul(splat(KP923879532), T3));
        T16 = vadd(TL, TM);
        Tx = vfma::<F>(splat(KP382683432), T3, vmul(splat(KP923879532), T6));
        TN = vsub(TL, TM);
    }
    {
        let Ta: Complex; let TO: Complex; let Td: Complex; let TP: Complex;
        {
            let T8: Complex; let T9: Complex; let Tb: Complex; let Tc: Complex;
            T8 = x[15];
            T9 = x[7];
            Ta = vsub(T8, T9);
            TO = vadd(T8, T9);
            Tb = x[3];
            Tc = x[11];
            Td = vsub(Tb, Tc);
            TP = vadd(Tb, Tc);
        }
        Te = vfma::<F>(splat(KP923879532), Ta, vmul(splat(KP382683432), Td));
        T17 = vadd(TO, TP);
        Ty = vfnms::<F>(splat(KP382683432), Ta, vmul(splat(KP923879532), Td));
        TQ = vsub(TO, TP);
    }
    {
        let T15: Complex; let T18: Complex; let T19: Complex; let T1a: Complex;
        T15 = vsub(T13, T14);
        T18 = vbyi(vsub(T16, T17));
        y[12] = vsub(T15, T18);
        y[4] = vadd(T15, T18);
        T19 = vadd(T13, T14);
        T1a = vadd(T16, T17);
        y[8] = vsub(T19, T1a);
        y[0] = vadd(T19, T1a);
    }
    {
        let TV: Complex; let T11: Complex; let T10: Complex; let T12: Complex; let TR_a: Complex; let TR_b: Complex; let TZ_a: Complex; let TZ_b: Complex;
        TR_a = splat(KP707106781);
        TR_b = vsub(TN, TQ);
        TV = vbyi(vfms::<F>(TR_a, TR_b, TU));
        T11 = vbyi(vfma::<F>(TR_a, TR_b, TU));
        TZ_a = splat(KP707106781);
        TZ_b = vadd(TN, TQ);
        T10 = vfnms::<F>(TZ_a, TZ_b, TY);
        T12 = vfma::<F>(TZ_a, TZ_b, TY);
        y[6] = vadd(TV, T10);
        y[14] = vsub(T12, T11);
        y[10] = vsub(T10, TV);
        y[2] = vadd(T11, T12);
    }
    {
        let Tr: Complex; let TB: Complex; let TA: Complex; let TC: Complex;
        {
            let Tf: Complex; let Tq: Complex; let Tw: Complex; let Tz: Complex;
            Tf = vsub(T7, Te);
            Tq = vfms::<F>(Tm_a, Tm_b, Tp);
            Tr = vbyi(vsub(Tf, Tq));
            TB = vbyi(vadd(Tq, Tf));
            Tw = vfnms::<F>(Tv_a, Tv_b, Tu);
            Tz = vsub(Tx, Ty);
            TA = vsub(Tw, Tz);
            TC = vadd(Tw, Tz);
        }
        y[5] = vadd(Tr, TA);
        y[13] = vsub(TC, TB);
        y[11] = vsub(TA, Tr);
        y[3] = vadd(TB, TC);
    }
    {
        let TF: Complex; let TJ: Complex; let TI: Complex; let TK: Complex;
        {
            let TD: Complex; let TE: Complex; let TG: Complex; let TH: Complex;
            TD = vfma::<F>(Tv_a, Tv_b, Tu);
            TE = vadd(T7, Te);
            TF = vadd(TD, TE);
            TJ = vsub(TD, TE);
            TG = vfma::<F>(Tm_a, Tm_b, Tp);
            TH = vadd(Tx, Ty);
            TI = vbyi(vadd(TG, TH));
            TK = vbyi(vsub(TH, TG));
        }
        y[15] = vsub(TF, TI);
        y[7] = vadd(TJ, TK);
        y[1] = vadd(TF, TI);
        y[9] = vsub(TJ, TK);
    }
}

/// dft/simd/common/n1bv_32.c, en AVX2 : les produits fusionnés aux sommes.
#[inline(always)]
pub(super) fn n1bv_32_avx2<F: Fma>(x: &[Complex; 32], y: &mut [Complex; 32]) {
    const KP555570233: f32 = 0.555570233019602224742830813948532874374937191_f64 as f32;
    const KP831469612: f32 = 0.831469612302545237078788377617905756738560812_f64 as f32;
    const KP195090322: f32 = 0.195090322016128267848284868477022240927691618_f64 as f32;
    const KP980785280: f32 = 0.980785280403230449126182236134239036973933731_f64 as f32;
    const KP382683432: f32 = 0.382683432365089771728459984030398866761344562_f64 as f32;
    const KP923879532: f32 = 0.923879532511286756128183189396788286822416626_f64 as f32;
    const KP707106781: f32 = 0.707106781186547524400844362104849039284835938_f64 as f32;
    let T2f: Complex; let T2k: Complex; let T2N: Complex; let T2M: Complex; let T19: Complex; let T1B: Complex; let Tb: Complex; let T1p: Complex; let TT: Complex; let T1v: Complex; let TY: Complex; let T1w: Complex; let T2E: Complex; let T2F: Complex; let T2G: Complex;
    let T24: Complex; let T2o: Complex; let TC: Complex; let T1s: Complex; let TH: Complex; let T1t: Complex; let T2B: Complex; let T2C: Complex; let T2D: Complex; let T1X: Complex; let T2n: Complex; let T2I: Complex; let T2J: Complex; let Tq: Complex; let T1A: Complex;
    let T14: Complex; let T1q: Complex; let T2c_a: Complex; let T2c_b: Complex; let T2l_a: Complex; let T2l_b: Complex;
    {
        let T3: Complex; let T2i: Complex; let T18: Complex; let T2j: Complex; let T6: Complex; let T2d: Complex; let T9: Complex; let T2e: Complex; let T15_a: Complex; let T15_b: Complex; let Ta_a: Complex; let Ta_b: Complex;
        {
            let T1: Complex; let T2: Complex; let T16: Complex; let T17: Complex;
            T1 = x[0];
            T2 = x[16];
            T3 = vsub(T1, T2);
            T2i = vadd(T1, T2);
            T16 = x[8];
            T17 = x[24];
            T18 = vsub(T16, T17);
            T2j = vadd(T16, T17);
        }
        {
            let T4: Complex; let T5: Complex; let T7: Complex; let T8: Complex;
            T4 = x[4];
            T5 = x[20];
            T6 = vsub(T4, T5);
            T2d = vadd(T4, T5);
            T7 = x[28];
            T8 = x[12];
            T9 = vsub(T7, T8);
            T2e = vadd(T7, T8);
        }
        T2f = vsub(T2d, T2e);
        T2k = vsub(T2i, T2j);
        T2N = vadd(T2d, T2e);
        T2M = vadd(T2i, T2j);
        T15_a = splat(KP707106781);
        T15_b = vsub(T6, T9);
        T19 = vfms::<F>(T15_a, T15_b, T18);
        T1B = vfma::<F>(T15_a, T15_b, T18);
        Ta_a = splat(KP707106781);
        Ta_b = vadd(T6, T9);
        Tb = vfnms::<F>(Ta_a, Ta_b, T3);
        T1p = vfma::<F>(Ta_a, Ta_b, T3);
    }
    {
        let TL: Complex; let T21: Complex; let TW: Complex; let T1Y: Complex; let TO: Complex; let T22: Complex; let TS: Complex; let T1Z: Complex;
        {
            let TJ: Complex; let TK: Complex; let TU: Complex; let TV: Complex;
            TJ = x[3];
            TK = x[19];
            TL = vsub(TJ, TK);
            T21 = vadd(TJ, TK);
            TU = x[31];
            TV = x[15];
            TW = vsub(TU, TV);
            T1Y = vadd(TU, TV);
        }
        {
            let TM: Complex; let TN: Complex; let TQ: Complex; let TR: Complex;
            TM = x[27];
            TN = x[11];
            TO = vsub(TM, TN);
            T22 = vadd(TM, TN);
            TQ = x[7];
            TR = x[23];
            TS = vsub(TQ, TR);
            T1Z = vadd(TQ, TR);
        }
        {
            let TP_a: Complex; let TP_b: Complex; let TX_a: Complex; let TX_b: Complex; let T20: Complex; let T23: Complex;
            TP_a = splat(KP707106781);
            TP_b = vsub(TL, TO);
            TT = vfms::<F>(TP_a, TP_b, TS);
            T1v = vfma::<F>(TP_a, TP_b, TS);
            TX_a = splat(KP707106781);
            TX_b = vadd(TL, TO);
            TY = vfnms::<F>(TX_a, TX_b, TW);
            T1w = vfma::<F>(TX_a, TX_b, TW);
            T2E = vadd(T1Y, T1Z);
            T2F = vadd(T21, T22);
            T2G = vsub(T2E, T2F);
            T20 = vsub(T1Y, T1Z);
            T23 = vsub(T21, T22);
            T24 = vfma::<F>(splat(KP923879532), T20, vmul(splat(KP382683432), T23));
            T2o = vfnms::<F>(splat(KP382683432), T20, vmul(splat(KP923879532), T23));
        }
    }
    {
        let Tu: Complex; let T1U: Complex; let TF: Complex; let T1R: Complex; let Tx: Complex; let T1V: Complex; let TB: Complex; let T1S: Complex;
        {
            let Ts: Complex; let Tt: Complex; let TD: Complex; let TE: Complex;
            Ts = x[5];
            Tt = x[21];
            Tu = vsub(Ts, Tt);
            T1U = vadd(Ts, Tt);
            TD = x[1];
            TE = x[17];
            TF = vsub(TD, TE);
            T1R = vadd(TD, TE);
        }
        {
            let Tv: Complex; let Tw: Complex; let Tz: Complex; let TA: Complex;
            Tv = x[29];
            Tw = x[13];
            Tx = vsub(Tv, Tw);
            T1V = vadd(Tv, Tw);
            Tz = x[9];
            TA = x[25];
            TB = vsub(Tz, TA);
            T1S = vadd(Tz, TA);
        }
        {
            let Ty_a: Complex; let Ty_b: Complex; let TG_a: Complex; let TG_b: Complex; let T1T: Complex; let T1W: Complex;
            Ty_a = splat(KP707106781);
            Ty_b = vsub(Tu, Tx);
            TC = vfms::<F>(Ty_a, Ty_b, TB);
            T1s = vfma::<F>(Ty_a, Ty_b, TB);
            TG_a = splat(KP707106781);
            TG_b = vadd(Tu, Tx);
            TH = vfnms::<F>(TG_a, TG_b, TF);
            T1t = vfma::<F>(TG_a, TG_b, TF);
            T2B = vadd(T1R, T1S);
            T2C = vadd(T1U, T1V);
            T2D = vsub(T2B, T2C);
            T1T = vsub(T1R, T1S);
            T1W = vsub(T1U, T1V);
            T1X = vfnms::<F>(splat(KP382683432), T1W, vmul(splat(KP923879532), T1T));
            T2n = vfma::<F>(splat(KP382683432), T1T, vmul(splat(KP923879532), T1W));
        }
    }
    {
        let Te: Complex; let T26: Complex; let To: Complex; let T29: Complex; let Th: Complex; let T27: Complex; let Tl: Complex; let T2a: Complex; let Ti: Complex; let Tp: Complex;
        {
            let Tc: Complex; let Td: Complex; let Tm: Complex; let Tn: Complex;
            Tc = x[2];
            Td = x[18];
            Te = vsub(Tc, Td);
            T26 = vadd(Tc, Td);
            Tm = x[30];
            Tn = x[14];
            To = vsub(Tm, Tn);
            T29 = vadd(Tm, Tn);
        }
        {
            let Tf: Complex; let Tg: Complex; let Tj: Complex; let Tk: Complex;
            Tf = x[10];
            Tg = x[26];
            Th = vsub(Tf, Tg);
            T27 = vadd(Tf, Tg);
            Tj = x[6];
            Tk = x[22];
            Tl = vsub(Tj, Tk);
            T2a = vadd(Tj, Tk);
        }
        T2I = vadd(T26, T27);
        T2J = vadd(T29, T2a);
        Ti = vfma::<F>(splat(KP382683432), Te, vmul(splat(KP923879532), Th));
        Tp = vfnms::<F>(splat(KP382683432), To, vmul(splat(KP923879532), Tl));
        Tq = vsub(Ti, Tp);
        T1A = vadd(Ti, Tp);
        {
            let T12: Complex; let T13: Complex; let T28: Complex; let T2b: Complex;
            T12 = vfnms::<F>(splat(KP382683432), Th, vmul(splat(KP923879532), Te));
            T13 = vfma::<F>(splat(KP923879532), To, vmul(splat(KP382683432), Tl));
            T14 = vsub(T12, T13);
            T1q = vadd(T12, T13);
            T28 = vsub(T26, T27);
            T2b = vsub(T29, T2a);
            T2c_a = splat(KP707106781);
            T2c_b = vsub(T28, T2b);
            T2l_a = splat(KP707106781);
            T2l_b = vadd(T28, T2b);
        }
    }
    {
        let T2L: Complex; let T2R: Complex; let T2Q: Complex; let T2S: Complex;
        {
            let T2H_a: Complex; let T2H_b: Complex; let T2K: Complex; let T2O: Complex; let T2P_a: Complex; let T2P_b: Complex;
            T2H_a = splat(KP707106781);
            T2H_b = vsub(T2D, T2G);
            T2K = vsub(T2I, T2J);
            T2L = vbyi(vfms::<F>(T2H_a, T2H_b, T2K));
            T2R = vbyi(vfma::<F>(T2H_a, T2H_b, T2K));
            T2O = vsub(T2M, T2N);
            T2P_a = splat(KP707106781);
            T2P_b = vadd(T2D, T2G);
            T2Q = vfnms::<F>(T2P_a, T2P_b, T2O);
            T2S = vfma::<F>(T2P_a, T2P_b, T2O);
        }
        y[12] = vadd(T2L, T2Q);
        y[28] = vsub(T2S, T2R);
        y[20] = vsub(T2Q, T2L);
        y[4] = vadd(T2R, T2S);
    }
    {
        let T2h: Complex; let T2r: Complex; let T2q: Complex; let T2s: Complex;
        {
            let T25: Complex; let T2g: Complex; let T2m: Complex; let T2p: Complex;
            T25 = vsub(T1X, T24);
            T2g = vfms::<F>(T2c_a, T2c_b, T2f);
            T2h = vbyi(vsub(T25, T2g));
            T2r = vbyi(vadd(T2g, T25));
            T2m = vfnms::<F>(T2l_a, T2l_b, T2k);
            T2p = vsub(T2n, T2o);
            T2q = vsub(T2m, T2p);
            T2s = vadd(T2m, T2p);
        }
        y[10] = vadd(T2h, T2q);
        y[26] = vsub(T2s, T2r);
        y[22] = vsub(T2q, T2h);
        y[6] = vadd(T2r, T2s);
    }
    {
        let T2V: Complex; let T2Z: Complex; let T2Y: Complex; let T30: Complex;
        {
            let T2T: Complex; let T2U: Complex; let T2W: Complex; let T2X: Complex;
            T2T = vadd(T2M, T2N);
            T2U = vadd(T2I, T2J);
            T2V = vsub(T2T, T2U);
            T2Z = vadd(T2T, T2U);
            T2W = vadd(T2B, T2C);
            T2X = vadd(T2E, T2F);
            T2Y = vbyi(vsub(T2W, T2X));
            T30 = vadd(T2W, T2X);
        }
        y[24] = vsub(T2V, T2Y);
        y[0] = vadd(T2Z, T30);
        y[8] = vadd(T2V, T2Y);
        y[16] = vsub(T2Z, T30);
    }
    {
        let T2v: Complex; let T2z: Complex; let T2y: Complex; let T2A: Complex;
        {
            let T2t: Complex; let T2u: Complex; let T2w: Complex; let T2x: Complex;
            T2t = vfma::<F>(T2l_a, T2l_b, T2k);
            T2u = vadd(T1X, T24);
            T2v = vadd(T2t, T2u);
            T2z = vsub(T2t, T2u);
            T2w = vfma::<F>(T2c_a, T2c_b, T2f);
            T2x = vadd(T2n, T2o);
            T2y = vbyi(vadd(T2w, T2x));
            T2A = vbyi(vsub(T2x, T2w));
        }
        y[30] = vsub(T2v, T2y);
        y[14] = vadd(T2z, T2A);
        y[2] = vadd(T2v, T2y);
        y[18] = vsub(T2z, T2A);
    }
    {
        let T1r: Complex; let T1C: Complex; let T1M: Complex; let T1K: Complex; let T1F: Complex; let T1N: Complex; let T1y: Complex; let T1J: Complex;
        T1r = vsub(T1p, T1q);
        T1C = vsub(T1A, T1B);
        T1M = vadd(T1p, T1q);
        T1K = vadd(T1B, T1A);
        {
            let T1D: Complex; let T1E: Complex; let T1u: Complex; let T1x: Complex;
            T1D = vfnms::<F>(splat(KP195090322), T1s, vmul(splat(KP980785280), T1t));
            T1E = vfma::<F>(splat(KP195090322), T1v, vmul(splat(KP980785280), T1w));
            T1F = vsub(T1D, T1E);
            T1N = vadd(T1D, T1E);
            T1u = vfma::<F>(splat(KP980785280), T1s, vmul(splat(KP195090322), T1t));
            T1x = vfnms::<F>(splat(KP195090322), T1w, vmul(splat(KP980785280), T1v));
            T1y = vsub(T1u, T1x);
            T1J = vadd(T1u, T1x);
        }
        {
            let T1z: Complex; let T1G: Complex; let T1P: Complex; let T1Q: Complex;
            T1z = vadd(T1r, T1y);
            T1G = vbyi(vadd(T1C, T1F));
            y[25] = vsub(T1z, T1G);
            y[7] = vadd(T1z, T1G);
            T1P = vbyi(vadd(T1K, T1J));
            T1Q = vadd(T1M, T1N);
            y[1] = vadd(T1P, T1Q);
            y[31] = vsub(T1Q, T1P);
        }
        {
            let T1H: Complex; let T1I: Complex; let T1L: Complex; let T1O: Complex;
            T1H = vsub(T1r, T1y);
            T1I = vbyi(vsub(T1F, T1C));
            y[23] = vsub(T1H, T1I);
            y[9] = vadd(T1H, T1I);
            T1L = vbyi(vsub(T1J, T1K));
            T1O = vsub(T1M, T1N);
            y[15] = vadd(T1L, T1O);
            y[17] = vsub(T1O, T1L);
        }
    }
    {
        let Tr: Complex; let T1a: Complex; let T1k: Complex; let T1i: Complex; let T1d: Complex; let T1l: Complex; let T10: Complex; let T1h: Complex;
        Tr = vsub(Tb, Tq);
        T1a = vsub(T14, T19);
        T1k = vadd(Tb, Tq);
        T1i = vadd(T19, T14);
        {
            let T1b: Complex; let T1c: Complex; let TI: Complex; let TZ: Complex;
            T1b = vfnms::<F>(splat(KP555570233), TC, vmul(splat(KP831469612), TH));
            T1c = vfma::<F>(splat(KP555570233), TT, vmul(splat(KP831469612), TY));
            T1d = vsub(T1b, T1c);
            T1l = vadd(T1b, T1c);
            TI = vfma::<F>(splat(KP831469612), TC, vmul(splat(KP555570233), TH));
            TZ = vfnms::<F>(splat(KP555570233), TY, vmul(splat(KP831469612), TT));
            T10 = vsub(TI, TZ);
            T1h = vadd(TI, TZ);
        }
        {
            let T11: Complex; let T1e: Complex; let T1n: Complex; let T1o: Complex;
            T11 = vadd(Tr, T10);
            T1e = vbyi(vadd(T1a, T1d));
            y[27] = vsub(T11, T1e);
            y[5] = vadd(T11, T1e);
            T1n = vbyi(vadd(T1i, T1h));
            T1o = vadd(T1k, T1l);
            y[3] = vadd(T1n, T1o);
            y[29] = vsub(T1o, T1n);
        }
        {
            let T1f: Complex; let T1g: Complex; let T1j: Complex; let T1m: Complex;
            T1f = vsub(Tr, T10);
            T1g = vbyi(vsub(T1d, T1a));
            y[21] = vsub(T1f, T1g);
            y[11] = vadd(T1f, T1g);
            T1j = vbyi(vsub(T1h, T1i));
            T1m = vsub(T1k, T1l);
            y[13] = vadd(T1j, T1m);
            y[19] = vsub(T1m, T1j);
        }
    }
}

/// dft/simd/common/n1fv_5.c, en AVX : sans fusion.
#[inline(always)]
pub(super) fn n1fv_5_avx(x: &[Complex; 5], y: &mut [Complex; 5]) {
    const KP250000000: f32 = 0.250000000000000000000000000000000000000000000_f64 as f32;
    const KP587785252: f32 = 0.587785252292473129168705954639072768597652438_f64 as f32;
    const KP951056516: f32 = 0.951056516295153572116439333379382143405698634_f64 as f32;
    const KP559016994: f32 = 0.559016994374947424102293417182819058860154590_f64 as f32;
    let T8: Complex; let T7: Complex; let Td: Complex; let T9: Complex; let Tc: Complex;
    T8 = x[0];
    {
        let T1: Complex; let T2: Complex; let T3: Complex; let T4: Complex; let T5: Complex; let T6: Complex;
        T1 = x[1];
        T2 = x[4];
        T3 = vadd(T1, T2);
        T4 = x[2];
        T5 = x[3];
        T6 = vadd(T4, T5);
        T7 = vmul(splat(KP559016994), vsub(T3, T6));
        Td = vsub(T4, T5);
        T9 = vadd(T3, T6);
        Tc = vsub(T1, T2);
    }
    y[0] = vadd(T8, T9);
    {
        let Te: Complex; let Tf: Complex; let Tb: Complex; let Tg: Complex; let Ta: Complex;
        Te = vbyi(vfma_unfused(splat(KP951056516), Tc, vmul(splat(KP587785252), Td)));
        Tf = vbyi(vfnms_unfused(splat(KP587785252), Tc, vmul(splat(KP951056516), Td)));
        Ta = vfnms_unfused(splat(KP250000000), T9, T8);
        Tb = vadd(T7, Ta);
        Tg = vsub(Ta, T7);
        y[1] = vsub(Tb, Te);
        y[3] = vsub(Tg, Tf);
        y[4] = vadd(Te, Tb);
        y[2] = vadd(Tf, Tg);
    }
}
