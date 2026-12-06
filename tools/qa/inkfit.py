"""Ink-level text overflow check: does the painted glyph run escape its box?

Usage: python out/inkfit.py out/tree-<scene>.json out/shots/<scene>.png [scale]

Rune does not wrap text unless asked, so a long label can paint past its
layout box and land on the control beside it. The tree only reports the layout
box, so this walks the rendered PNG instead: for every text node it derives
the local background from the row's margin, finds the right-most ink column
inside the box, and then asks whether ink of the same colour carries on past
the box edge.
"""
import io
import json
import sys


def load(path):
    d = json.load(io.open(path, encoding="utf-8"))
    return d["elements"], d.get("viewport") or [400.0, 640.0]


def close(a, b, tol=42):
    return abs(a[0] - b[0]) + abs(a[1] - b[1]) + abs(a[2] - b[2]) <= tol


def differs(a, b, tol=48):
    return abs(a[0] - b[0]) + abs(a[1] - b[1]) + abs(a[2] - b[2]) >= tol


def main():
    tree, png = sys.argv[1], sys.argv[2]
    scale = int(sys.argv[3]) if len(sys.argv) > 3 else 2
    els, vp = load(tree)

    from PIL import Image
    im = Image.open(png).convert("RGB")
    px = im.load()
    W, H = im.size

    controls = [e for e in els if e.get("key") and e.get("role") in ("button", "tab", "switch")]
    bad = []
    for e in els:
        if e.get("role") != "text":
            continue
        text = (e.get("text") or "").strip()
        r = e.get("rect") or [0, 0, 0, 0]
        if not text or r[2] < 2 or r[3] < 2:
            continue
        x0, y0 = int(r[0] * scale), int(r[1] * scale)
        x1, y1 = int((r[0] + r[2]) * scale), int((r[1] + r[3]) * scale)
        if x0 < 1 or y0 < 0 or x1 >= W or y1 >= H:
            continue
        # Local background: the most common colour along the row just above the text.
        band = []
        for x in range(x0, min(x1 + 12, W)):
            band.append(px[x, max(0, y0 - 1)])
        bg = max(set(band), key=band.count)

        def has_ink(x):
            for y in range(y0, y1):
                if differs(px[x, y], bg):
                    return True
            return False

        cols = [has_ink(x) for x in range(x0, min(x1 + 24 * scale, W))]
        last_in = max((i for i, h in enumerate(cols[: x1 - x0]) if h), default=None)
        if last_in is None:
            continue
        # Ink beyond the box, allowing a 1px antialias gap only.
        escape = None
        gap = 0
        for i in range(x1 - x0, len(cols)):
            if cols[i]:
                escape = i
                break
            gap += 1
            if gap > scale:
                break
        if escape is None:
            continue
        over_css = (escape - (x1 - x0)) / scale
        under = ""
        for c in controls:
            cr = c["rect"]
            if cr[0] - 1 <= r[0] + r[2] + over_css and cr[0] + cr[2] >= r[0] + r[2]:
                if cr[1] < r[1] + r[3] and cr[1] + cr[3] > r[1]:
                    under = f" -> into {c['key']} at x={cr[0]:.0f}"
                    break
        bad.append((over_css, text, r, under))

    bad.sort(key=lambda b: -b[0])
    print(f"{png}: {len(bad)} text escape(s)")
    for over, text, r, under in bad:
        print(f"  +{over:5.1f}px  rect=[{r[0]:.0f},{r[1]:.0f} {r[2]:.0f}x{r[3]:.0f}] {text[:34]!r}{under}")


if __name__ == "__main__":
    main()