"""Generate app/src-tauri/icons/icon.ico (PNG-in-ICO, 16/32/48/256 px) with no third-party libraries.
Design: rounded square in indigo with a white "</>" glyph drawn from rectangles.

    python app/tools/make_icon.py
"""
import struct
import zlib
from pathlib import Path


def png(size: int) -> bytes:
    bg, fg = (79, 70, 229, 255), (255, 255, 255, 255)
    r = size * 0.22
    px = [[(0, 0, 0, 0)] * size for _ in range(size)]

    def inside_round(x, y):
        cx = min(max(x, r), size - 1 - r)
        cy = min(max(y, r), size - 1 - r)
        return (x - cx) ** 2 + (y - cy) ** 2 <= r * r

    for y in range(size):
        for x in range(size):
            if inside_round(x + 0.5, y + 0.5):
                px[y][x] = bg
    t = max(1, round(size * 0.07))  # stroke thickness

    def dot(x, y):
        for dy in range(t):
            for dx in range(t):
                xx, yy = int(x) + dx, int(y) + dy
                if 0 <= xx < size and 0 <= yy < size:
                    px[yy][xx] = fg

    def line(x0, y0, x1, y1):
        n = int(max(abs(x1 - x0), abs(y1 - y0)) * 2) + 1
        for i in range(n + 1):
            dot(x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n)

    s = size
    line(0.36 * s, 0.30 * s, 0.18 * s, 0.50 * s); line(0.18 * s, 0.50 * s, 0.36 * s, 0.70 * s)   # <
    line(0.64 * s, 0.30 * s, 0.82 * s, 0.50 * s); line(0.82 * s, 0.50 * s, 0.64 * s, 0.70 * s)   # >
    line(0.56 * s, 0.24 * s, 0.44 * s, 0.76 * s)                                              # /
    raw = b"".join(b"\x00" + bytes(c for p in row for c in p) for row in px)

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def ico(sizes=(16, 32, 48, 256)) -> bytes:
    images = [png(s) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, data = b"", b""
    for s, img in zip(sizes, images):
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(img), offset + len(data))
        data += img
    return header + entries + data


if __name__ == "__main__":
    out = Path(__file__).resolve().parents[1] / "src-tauri" / "icons" / "icon.ico"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(ico())
    print(out, out.stat().st_size, "bytes")
