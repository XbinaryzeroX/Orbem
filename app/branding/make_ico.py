"""Pack the app-icon PNGs into a Windows .ico (PNG entries: small cut at 16-32 px, full mark from 48 px)."""
import struct, sys, os
sizes = [16, 24, 32, 48, 64, 128, 256]
def png(n):
    name = f"orbem-app-icon-small-{n}.png" if n <= 32 else f"orbem-app-icon-{n}.png"
    for cand in (name, name.replace(f"-{n}.png", f"@{n}.png"), name.replace(f"-{n}.png", f"_{n}.png")):
        p = os.path.join("final", "png", cand)
        if os.path.exists(p): return open(p, "rb").read()
    raise FileNotFoundError(name)
data = [png(n) for n in sizes]
out = struct.pack("<HHH", 0, 1, len(sizes))
offset = 6 + 16 * len(sizes)
for n, d in zip(sizes, data):
    out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(d), offset)
    offset += len(d)
open(sys.argv[1], "wb").write(out + b"".join(data))
print("wrote", sys.argv[1], len(out) + sum(map(len, data)), "bytes,", sizes)
