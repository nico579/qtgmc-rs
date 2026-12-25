"""Empreintes du DCT de MVTools calculé par une DLL FFTW, pour le test de fftw/dct.rs.

Usage : python -I tools/fftw_pins.py CHEMIN/libfftw3f-3.dll

Même plan que dctInit dans MVTools : fftwf_plan_r2r_2d(n, n, REDFT10,
REDFT10, FFTW_ESTIMATE), en simple précision. Pour chaque taille, 64 blocs
d'octets tirés par le générateur congruentiel du test (multiplicateur de
Knuth, octet de poids fort), transformés ; l'empreinte FNV-1a 64 bits porte
sur les coefficients float32, octets petit-boutistes. Le test
`dct_matches_fftw` de src/fftw/dct.rs refait le même calcul avec le port.
"""
import ctypes
import struct
import sys

dll = ctypes.CDLL(sys.argv[1])
FFTW_REDFT10 = 5
FFTW_ESTIMATE = 1 << 6
dll.fftwf_malloc.restype = ctypes.c_void_p
dll.fftwf_malloc.argtypes = [ctypes.c_size_t]
dll.fftwf_plan_r2r_2d.restype = ctypes.c_void_p
dll.fftwf_plan_r2r_2d.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p,
                                   ctypes.c_int, ctypes.c_int, ctypes.c_uint]
dll.fftwf_execute.argtypes = [ctypes.c_void_p]
M64 = (1 << 64) - 1

for n in (4, 8, 16, 32, 64, 128):
    nn = n * n
    src = dll.fftwf_malloc(4 * nn)
    out = dll.fftwf_malloc(4 * nn)
    plan = dll.fftwf_plan_r2r_2d(n, n, src, out, FFTW_REDFT10, FFTW_REDFT10, FFTW_ESTIMATE)
    state = n
    h = 0xCBF29CE484222325
    for _ in range(64):
        block = []
        for _ in range(nn):
            state = (state * 6364136223846793005 + 1442695040888963407) & M64
            block.append(state >> 56)
        ctypes.memmove(src, struct.pack(f"<{nn}f", *block), 4 * nn)
        dll.fftwf_execute(plan)
        for byte in ctypes.string_at(out, 4 * nn):
            h = ((h ^ byte) * 0x100000001B3) & M64
    print(f"({n}, 0x{h:016x}),")
