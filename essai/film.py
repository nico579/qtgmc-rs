"""Écrit un film entrelacé de synthèse, pour répéter l'essai là où le match n'est pas : film.py SORTIE IMAGES"""
import math
import random
import sys

W, H = 704, 576
random.seed(1)
wave = [(random.uniform(0.02, 0.9), random.uniform(-0.9, 0.9), random.uniform(0, 6.3), random.uniform(4, 16)) for _ in range(8)]
grain = bytes(random.randrange(256) for _ in range(1 << 16))
picture = []
for y in range(H + 400):
    row = bytearray(W + 700)
    for x in range(W + 700):
        v = 120 + sum(a * math.sin(fx * x + fy * y + p) for fx, fy, p, a in wave) + (grain[(x * 7 + y * 251) & 0xFFFF] >> 5)
        row[x] = max(16, min(235, int(v)))
    picture.append(bytes(row))
grey = bytes([128]) * (W * H // 2)
with open(sys.argv[1], "wb") as out:
    out.write(b"YUV4MPEG2 W704 H576 F30:1 It A12:11 C420jpeg\n")
    for n in range(int(sys.argv[2])):
        shift = [(int(300 + 280 * math.sin(t / 37)), int(190 + 180 * math.cos(t / 53))) for t in (2 * n, 2 * n + 1)]
        out.write(b"FRAME\n" + b"".join(picture[y + shift[y & 1][1]][shift[y & 1][0] :][:W] for y in range(H)) + grey)
