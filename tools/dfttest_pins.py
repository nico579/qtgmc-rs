"""Empreintes des transformées de dfttest calculées par la DLL FFTW de la
référence, pour le test `dft16_matches_fftw` de src/fftw/dft.rs.

Usage : python -I tools/dfttest_pins.py CHEMIN/libfftw3f-3.dll tools/fftwf-wisdom.txt [--dfttest]

Mêmes plans que dfttest (DFTTest.cpp, r6 comme r7) pour sbsize=16 :
fftwf_plan_dft_r2c_2d(16, 16) et fftwf_plan_dft_c2r_2d(16, 16) pour
tbsize=1, fftwf_plan_dft_r2c_3d(tbsize, 16, 16) et son inverse sinon,
FFTW_PATIENT | FFTW_DESTROY_INPUT, en simple précision. FFTW choisit ces plans
en chronométrant : ils sont pris de la sagesse figée (FFTW_WISDOM_ONLY), relue
après l'initialisation des fils que font les débruiteurs, sans quoi FFTW la
refuse. Pour chaque forme, 64 blocs de valeurs tirées par le générateur
congruentiel du test (multiplicateur de Knuth ; 24 bits de poids fort, centrés
puis divisés par 2^15, exacts en float32), transformés ; l'empreinte FNV-1a 64
bits porte sur la sortie float32, octets petit-boutistes. Pour l'inverse, les
valeurs tirées remplissent tout le tableau complexe.

Avec --dfttest (il faut alors le Python de l'environnement de référence), les
empreintes de DFTTest lui-même, pour le test `dfttest_matches_vapoursynth` de
src/dfttest.rs : un clip synthétique de 5 images de 72 × 40 en 4:2:2, dont
chaque pixel vaut (7x + 5y + 13n + 64p + bruit) modulo 256, le bruit (de 0 à
31) tiré par le même générateur, image après image, plan après plan, ligne
après ligne ; filtré par core.dfttest.DFTTest dans trois réglages, sur un seul
fil, la sagesse figée ; l'empreinte porte sur les octets de toutes les images,
plan après plan, ligne après ligne.
"""
import ctypes
import struct
import sys

dll = ctypes.CDLL(sys.argv[1])
dll.fftwf_init_threads()
dll.fftwf_make_planner_thread_safe()
if not dll.fftwf_import_wisdom_from_filename(sys.argv[2].encode()):
    sys.exit(f"{sys.argv[2]} : sagesse refusée")
FLAGS = (1 << 5) | 1 | (1 << 21)  # FFTW_PATIENT | FFTW_DESTROY_INPUT | FFTW_WISDOM_ONLY
P = ctypes.c_void_p
dll.fftwf_malloc.restype = P
dll.fftwf_malloc.argtypes = [ctypes.c_size_t]
for name, dims in (("r2c_2d", 2), ("c2r_2d", 2), ("r2c_3d", 3), ("c2r_3d", 3)):
    f = getattr(dll, f"fftwf_plan_dft_{name}")
    f.restype = P
    f.argtypes = [ctypes.c_int] * dims + [P, P, ctypes.c_uint]
dll.fftwf_execute.argtypes = [P]
M64 = (1 << 64) - 1


def draw(state, count):
    """count valeurs du générateur, et l'état final."""
    out = []
    for _ in range(count):
        state = (state * 6364136223846793005 + 1442695040888963407) & M64
        out.append(((state >> 40) - (1 << 23)) / 32768.0)
    return out, state


if "--dfttest" in sys.argv:
    import vapoursynth as vs

    core = vs.core
    core.num_threads = 1
    W, H, N = 72, 40, 5
    clip = core.std.BlankClip(width=W, height=H, format=vs.YUV422P8, length=N)
    state = 42
    data = []
    for n in range(N):
        planes = []
        for pl, (w, h) in enumerate(((W, H), (W // 2, H), (W // 2, H))):
            rows = []
            for y in range(h):
                row = bytearray(w)
                for x in range(w):
                    state = (state * 6364136223846793005 + 1442695040888963407) & M64
                    row[x] = (7 * x + 5 * y + 13 * n + 64 * pl + (state >> 59)) & 255
                rows.append(row)
            planes.append(rows)
        data.append(planes)

    def fill(n, f):
        out = f.copy()
        for pl in range(3):
            m = memoryview(out[pl])
            for y, row in enumerate(data[n][pl]):
                for x, v in enumerate(row):
                    m[y, x] = v
        return out

    clip = core.std.ModifyFrame(clip, clip, fill)
    for sigma, tb, planes in ((8.0, 1, [0]), (8.0, 3, [0]), (16.0, 5, [0, 1, 2])):
        out = clip.dfttest.DFTTest(sigma=sigma, tbsize=tb, planes=planes)
        h = 0xCBF29CE484222325
        for f in out.frames():
            for pl in range(3):
                m = memoryview(f[pl])
                for y in range(m.shape[0]):
                    for x in range(m.shape[1]):
                        h = ((h ^ m[y, x]) * 0x100000001B3) & M64
        print(f"({sigma}, {tb}, &{planes}, 0x{h:016x}),")
    sys.exit(0)

for t in (1, 3, 5):
    nr, nc = t * 256, t * 16 * 9 * 2
    real, cplx = dll.fftwf_malloc(4 * nr), dll.fftwf_malloc(4 * nc)
    for kind in ("r2c", "c2r"):
        dims = (16, 16) if t == 1 else (t, 16, 16)
        f = getattr(dll, f"fftwf_plan_dft_{kind}_{len(dims)}d")
        plan = f(*dims, real, cplx, FLAGS) if kind == "r2c" else f(*dims, cplx, real, FLAGS)
        if not plan:
            sys.exit(f"{kind} {t}x16x16 : absent de la sagesse")
        src, dst, n_in, n_out = (real, cplx, nr, nc) if kind == "r2c" else (cplx, real, nc, nr)
        state = 1000 * t + (kind == "c2r")
        h = 0xCBF29CE484222325
        for _ in range(64):
            vals, state = draw(state, n_in)
            ctypes.memmove(src, struct.pack(f"<{n_in}f", *vals), 4 * n_in)
            dll.fftwf_execute(plan)
            for byte in ctypes.string_at(dst, 4 * n_out):
                h = ((h ^ byte) * 0x100000001B3) & M64
        print(f"({t}, \"{kind}\", 0x{h:016x}),")
