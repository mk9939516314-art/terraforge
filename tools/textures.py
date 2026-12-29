"""Original 16x16 textures, generated from a fixed palette and seed."""
import random, struct, zlib
PAL = {"grass": (86,148,72), "soil": (122,88,62), "stone": (118,122,130), "sand": (214,196,142), "water": (52,108,176), "wood": (150,108,66)}
def png(path, w, h, px):
    raw = b"".join(b"\0" + bytes(c for p in px[y*w:(y+1)*w] for c in p) for y in range(h))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
def tile(name):
    r = random.Random(name)
    out = []
    for y in range(16):
        for x in range(16):
            d = r.choice((-14, -6, 0, 0, 8))
            if name == "wood" and x % 5 == 0: d -= 28
            if name == "water" and (y + x // 4) % 6 == 0: d += 24
            out.append(tuple(max(0, min(255, c + d)) for c in PAL[name]))
    return out
tiles = [tile(n) for n in PAL]
S = 8
W = 16 * len(tiles) * S
sheet = [tiles[(x//S)//16][(y//S)*16 + (x//S)%16] for y in range(16*S) for x in range(W)]
png("progress/01-foundation/textures.png", W, 16*S, sheet)
