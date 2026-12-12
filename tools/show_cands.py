"""Disegna i candidati del rilevatore (SCANNIO_DEBUG_DIR) sull'immagine di lavoro."""
import sys
from PIL import Image, ImageDraw
d = sys.argv[1]
im = Image.open(f"{d}/0_work.pgm").convert("RGB")
dr = ImageDraw.Draw(im)
rows = [l.split() for l in open(f"{d}/0_cands.txt")]
rows.sort(key=lambda r: -float(r[0]))
seen = []
cols = ["red", "lime", "blue", "orange", "magenta", "cyan"]
for r in rows:
    pts = [float(v) for v in r[2:]]
    key = tuple(round(v / 15) for v in pts)
    if key in seen:
        continue
    seen.append(key)
    c = cols[len(seen) - 1]
    dr.line([(pts[0], pts[1]), (pts[2], pts[3]), (pts[4], pts[5]), (pts[6], pts[7]), (pts[0], pts[1])], fill=c, width=2)
    print(c, r[0], r[1])
    if len(seen) == len(cols):
        break
im.save(f"{d}/cands.png")
