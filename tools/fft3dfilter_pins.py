"""Empreintes de FFT3DFilter R2 et de ses transformées, calculées par la
référence, pour les tests de src/fftw/dft.rs (`dft32_matches_fftw`) et de
src/fft3dfilter.rs.

Usage : python -I tools/fft3dfilter_pins.py CHEMIN/libfftw3f-3.dll tools/fftwf-wisdom.txt [--filter [--export-wisdom]]

Les transformées : le plan de FFT3DFilter, fftwf_plan_many_dft_r2c(2,
{32, 32}, 504, entrée contiguë, sortie au pas de 18 complexes par ligne)
et son inverse, FFTW_MEASURE | FFTW_DESTROY_INPUT, pris de la sagesse figée
(FFTW_WISDOM_ONLY, après l'initialisation des fils). 504 blocs, la taille de la
chroma 4:2:2 d'une image de 720 x 576 ; deux passages, aller et retour, de
valeurs tirées par le générateur congruentiel des tests (24 bits de poids
fort, centrés puis divisés par 2^15). L'empreinte FNV-1a 64 bits porte sur la
sortie float32 : pour l'aller, les 17 complexes écrits de chaque ligne, FFTW
laissant le dix-huitième tel quel.

Avec --filter (il faut alors le Python de l'environnement de référence), les
empreintes de FFT3DFilter lui-même, pour le test
`fft3dfilter_matches_vapoursynth` de src/fft3dfilter.rs : un clip synthétique
de 7 images de 112 × 96 en 4:2:0, dont chaque pixel vaut (7x + 5y + 13n + 64p
+ bruit) modulo 256, le bruit (de 0 à 63) tiré par le générateur congruentiel,
image après image, plan après plan, ligne après ligne ; les 24 premières
colonnes de chaque plan (48 pour la luma) valent 255, pour que le défaut du
miroir gauche de FFT3DFilter R2 (voir docs/debruiteurs.md) ne change rien ;
filtré par core.fft3dfilter.FFT3DFilter dans trois réglages, sur un seul fil,
la sagesse figée ; l'empreinte porte sur les octets de toutes les images, plan
après plan, ligne après ligne. --export-wisdom ajoute à la sagesse les plans
que FFT3DFilter mesure pour ces tailles (42 et 20 blocs), puis la réécrit.
"""
import ctypes
import struct
import sys

dll = ctypes.CDLL(sys.argv[1])
dll.fftwf_init_threads()
dll.fftwf_make_planner_thread_safe()
if not dll.fftwf_import_wisdom_from_filename(sys.argv[2].encode()):
    sys.exit(f"{sys.argv[2]} : sagesse refusée")
M64 = (1 << 64) - 1
P, I = ctypes.c_void_p, ctypes.c_int
IA = ctypes.POINTER(ctypes.c_int)
dll.fftwf_malloc.restype = P
dll.fftwf_malloc.argtypes = [ctypes.c_size_t]
for name in ("fftwf_plan_many_dft_r2c", "fftwf_plan_many_dft_c2r"):
    f = getattr(dll, name)
    f.restype = P
    f.argtypes = [I, IA, I, P, IA, I, I, P, IA, I, I, ctypes.c_uint]
dll.fftwf_execute.argtypes = [P]
FLAGS = 0 | 1 | (1 << 21)  # FFTW_MEASURE | FFTW_DESTROY_INPUT | FFTW_WISDOM_ONLY


def fnv(h, data):
    for byte in data:
        h = ((h ^ byte) * 0x100000001B3) & M64
    return h


if "--filter" in sys.argv:
    import vapoursynth as vs

    core = vs.core
    core.num_threads = 1
    W, H, N = 112, 96, 7
    clip = core.std.BlankClip(width=W, height=H, format=vs.YUV420P8, length=N)
    state = 77
    data = []
    for n in range(N):
        planes = []
        for pl, (w, h, white) in enumerate(((W, H, 48), (W // 2, H // 2, 24), (W // 2, H // 2, 24))):
            rows = []
            for y in range(h):
                row = bytearray(w)
                for x in range(w):
                    state = (state * 6364136223846793005 + 1442695040888963407) & M64
                    row[x] = 255 if x < white else (7 * x + 5 * y + 13 * n + 64 * pl + (state >> 58)) & 255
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
    for sigma, bt, planes in ((2.0, 1, [0, 1, 2]), (3.0, 3, [0]), (1.5, 5, [0, 1, 2])):
        out = clip.fft3dfilter.FFT3DFilter(sigma=sigma, bt=bt, planes=planes, ncpu=1)
        h = 0xCBF29CE484222325
        for f in out.frames():
            for pl in range(3):
                m = memoryview(f[pl])
                for y in range(m.shape[0]):
                    for x in range(m.shape[1]):
                        h = ((h ^ m[y, x]) * 0x100000001B3) & M64
        print(f"({sigma}, {bt}, &{planes}, 0x{h:016x}),")
    if "--export-wisdom" in sys.argv:
        if not dll.fftwf_export_wisdom_to_filename(sys.argv[2].encode()):
            sys.exit(f"{sys.argv[2]} : écriture refusée")
        print("sagesse réécrite")
    sys.exit(0)


def draw(state, count):
    out = []
    for _ in range(count):
        state = (state * 6364136223846793005 + 1442695040888963407) & M64
        out.append(((state >> 40) - (1 << 23)) / 32768.0)
    return out, state


BLOCKS = 504
ndim, inembed, onembed = (I * 2)(32, 32), (I * 2)(32, 32), (I * 2)(32, 18)
real = dll.fftwf_malloc(4 * 1024 * BLOCKS)
cplx = dll.fftwf_malloc(8 * 576 * BLOCKS)
r2c = dll.fftwf_plan_many_dft_r2c(2, ndim, BLOCKS, real, inembed, 1, 1024, cplx, onembed, 1, 576, FLAGS)
c2r = dll.fftwf_plan_many_dft_c2r(2, ndim, BLOCKS, cplx, onembed, 1, 576, real, inembed, 1, 1024, FLAGS)
if not r2c or not c2r:
    sys.exit(f"plans de {BLOCKS} blocs absents de la sagesse")
for kind in ("r2c", "c2r"):
    state = 3200 + (kind == "c2r")
    h = 0xCBF29CE484222325
    if kind == "r2c":
        vals, state = draw(state, 1024 * BLOCKS)
        ctypes.memmove(real, struct.pack(f"<{len(vals)}f", *vals), 4 * len(vals))
        dll.fftwf_execute(r2c)
        out = ctypes.string_at(cplx, 8 * 576 * BLOCKS)
        for row in range(32 * BLOCKS):
            h = fnv(h, out[row * 144 : row * 144 + 136])
    else:
        vals, state = draw(state, 2 * 576 * BLOCKS)
        ctypes.memmove(cplx, struct.pack(f"<{len(vals)}f", *vals), 4 * len(vals))
        dll.fftwf_execute(c2r)
        h = fnv(h, ctypes.string_at(real, 4 * 1024 * BLOCKS))
    print(f"(\"{kind}\", 0x{h:016x}),")
