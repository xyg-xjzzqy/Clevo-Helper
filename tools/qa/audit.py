"""Structural layout audit over a rune `--tree` dump.

Usage: python out/audit.py out/tree-overview.json [--tolerance 1.0]

Reports, in priority order:
  TEXTFIT  a single-line text whose estimated glyphs are wider than its box
           (rune does not wrap by default, so the glyphs paint outside)
  UNDER    text glyphs painted on top of a keyed control (switch/chip/button)
  BLEED    child painted outside its parent box
  OVERLAP  two keyed (interactive) elements sharing area
  SIBOVER  two siblings of one parent sharing more than a quarter of their area
  TINY     text whose box is thinner than its glyphs need
  OFFGRID  siblings whose vertical centres disagree inside a row
"""
import io
import json
import sys
import unicodedata


def load(path):
    d = json.load(io.open(path, encoding="utf-8"))
    return d["elements"], d.get("viewport") or [400.0, 640.0]


def box(el):
    r = el.get("rect") or [0, 0, 0, 0]
    return (r[0], r[1], r[0] + r[2], r[1] + r[3])


def clip(b, outer):
    x0 = max(b[0], outer[0])
    y0 = max(b[1], outer[1])
    x1 = min(b[2], outer[2])
    y1 = min(b[3], outer[3])
    if x1 <= x0 or y1 <= y0:
        return 0.0
    return (x1 - x0) * (y1 - y0)


def area(b):
    return max(0.0, b[2] - b[0]) * max(0.0, b[3] - b[1])


_FONTS = {}


def _font(size, weight, latin=False):
    """Microsoft YaHei / Segoe UI at the requested weight, or None without Pillow.

    Rune resolves Latin runs to Segoe UI and CJK runs to Microsoft YaHei, and the
    two disagree by ~10 % on Latin strings, so pure-ASCII text is measured with
    the font that actually draws it — otherwise every Latin label reports a
    phantom overflow.
    """
    try:
        from PIL import ImageFont
    except ImportError:
        return None
    bold = weight >= 650.0
    key = (int(round(size)), bold, latin)
    if key not in _FONTS:
        if latin:
            path = r"C:\Windows\Fonts\segoeuib.ttf" if bold else r"C:\Windows\Fonts\segoeui.ttf"
        else:
            path = r"C:\Windows\Fonts\msyhbd.ttc" if bold else r"C:\Windows\Fonts\msyh.ttc"
        try:
            _FONTS[key] = ImageFont.truetype(path, int(round(size)))
        except OSError:
            _FONTS[key] = None
    return _FONTS[key]


def glyph_width(s, size, weight=400.0):
    """Advance width of `s`, measured in the real font when Pillow is present.

    Rune lays out marginally tighter than FreeType reports, so callers compare
    with a small tolerance instead of demanding an exact fit.
    """
    # 只要串里没有 CJK 汉字，就按拉丁字体量：rune 把 °、→、· 这类符号也交给
    # Segoe UI，用雅黑量会虚胖 ~10%，把「96°C → 100%」这种读数误报成溢出。
    latin = not any("\u4e00" <= ch <= "\u9fff" for ch in s if ch != "\n")
    font = _font(size, weight, latin)
    if font is not None:
        return float(font.getlength(s))
    w = 0.0
    for ch in s:
        if ch == "\n":
            continue
        ea = unicodedata.east_asian_width(ch)
        if ea in ("W", "F"):
            w += size
        elif ch == " " or ch == "\t":
            w += size * 0.30
        elif ch.isdigit():
            w += size * 0.56
        elif ch.isupper():
            w += size * 0.63
        elif ch.isalpha():
            w += size * 0.52
        else:
            w += size * 0.45
    return w


def is_control(el):
    role = el.get("role") or ""
    return bool(el.get("key")) and role in ("button", "tab", "switch", "checkbox", "radio")


def main():
    path = sys.argv[1]
    tol = 1.0
    if "--tolerance" in sys.argv:
        tol = float(sys.argv[sys.argv.index("--tolerance") + 1])

    els, vp = load(path)
    by_path = {}
    for e in els:
        by_path[e.get("path", "")] = e

    problems = []

    # TEXTFIT / UNDER: text has no wrap by default, so its glyph run must fit
    # the box; when it does not, it paints over whatever sits to its right.
    controls = [e for e in els if is_control(e)]
    for e in els:
        if e.get("role") != "text":
            continue
        content = (e.get("text") or "").strip()
        if not content:
            continue
        b = box(e)
        st = e.get("textStyle") or {}
        size = float(st.get("size") or 13.0)
        lh = float(st.get("lineHeight") or size * 1.25)
        lines = max(1, int(round((b[3] - b[1]) / lh))) if lh > 0 else 1
        need = glyph_width(content, size, float(st.get("weight") or 400.0))
        if lines > 1:
            need /= lines
        over = need - (b[2] - b[0])
        if over > 8.0:
            problems.append(("TEXTFIT", f"{content[:26]!r} needs {need:.0f} in "
                                        f"{b[2] - b[0]:.0f} (+{over:.0f}) rect={b}"))
            glyph = (b[0], b[1], b[0] + need, b[3])
            ep = e.get("path", "")
            for c in controls:
                cp = c.get("path", "")
                # A label living inside its own control is not an overlap.
                if ep.startswith(cp + "/") or cp.startswith(ep + "/"):
                    continue
                cb = box(c)
                shared = clip(glyph, cb)
                if shared > 40.0:
                    problems.append(("UNDER", f"{content[:20]!r} runs into "
                                              f"{c.get('key')} ({shared:.0f}px^2)"))

    # BLEED: compare each element to its parent path.
    for e in els:
        p = e.get("path", "")
        parent_path = p.rsplit("/", 1)[0] if "/" in p else ""
        parent = by_path.get(parent_path)
        if parent is None:
            continue
        b, pb = box(e), box(parent)
        # Scrolling pages may be taller than their viewport, but nothing may
        # stick out sideways: horizontal overflow is always a layout bug.
        if (parent.get("key") or "").startswith("page-"):
            right = b[0] + b[2]
            if right > pb[0] + pb[2] + tol or b[0] < pb[0] - tol:
                problems.append(("CLIP", f"{(e.get('key') or e.get('role'))} "
                                         f"x={b[0]:.1f}..{b[0] + b[2]:.1f} inside "
                                         f"x={pb[0]:.1f}..{pb[0] + pb[2]:.1f}"))
            continue
        dx = max(pb[0] - b[0], b[2] - pb[2])
        dy = max(pb[1] - b[1], b[3] - pb[3])
        if dx > tol or dy > tol:
            problems.append(
                ("BLEED", f"{e.get('key') or e.get('role')} {p.rsplit('/', 1)[-1]} "
                          f"rect={b} parent={pb} dx={dx:.1f} dy={dy:.1f}")
            )

    # OVERLAP among keyed interactive elements.
    for i in range(len(controls)):
        for j in range(i + 1, len(controls)):
            a, b = box(controls[i]), box(controls[j])
            shared = clip(a, b)
            small = min(area(a), area(b))
            if small > 0 and shared / small > 0.25:
                problems.append(
                    ("OVERLAP", f"{controls[i]['key']} {a} vs {controls[j]['key']} {b} "
                                f"shared={shared / small:.0%}")
                )

    # SIBOVER: siblings that paint over each other (a collapsed box, a control
    # that was laid out on top of a label, and so on).
    groups = {}
    for e in els:
        p = e.get("path", "")
        groups.setdefault(p.rsplit("/", 1)[0] if "/" in p else "", []).append(e)
    for parent_path, kids in groups.items():
        for i in range(len(kids)):
            for j in range(i + 1, len(kids)):
                a, b = box(kids[i]), box(kids[j])
                shared = clip(a, b)
                small = min(area(a), area(b))
                if small <= 4.0:
                    continue
                if shared / small > 0.25:
                    na = kids[i].get("key") or (kids[i].get("text") or kids[i].get("role") or "?")
                    nb = kids[j].get("key") or (kids[j].get("text") or kids[j].get("role") or "?")
                    problems.append(("SIBOVER", f"{na!s:.24} {a} vs {nb!s:.24} {b} "
                                                 f"shared={shared / small:.0%}"))

    # TINY: text boxes shorter than 11 points get clipped glyphs.
    for e in els:
        if e.get("role") != "text" or not (e.get("text") or "").strip():
            continue
        b = box(e)
        if b[3] - b[1] < 11.0:
            problems.append(("TINY", f"{e['text'][:18]!r} h={b[3] - b[1]:.1f} rect={b}"))

    # OFFGRID: siblings that share a row must share a vertical centre.
    for parent_path, kids in groups.items():
        parent = by_path.get(parent_path)
        if parent is None or parent.get("role") != "group":
            continue
        parent_box = box(parent)
        sized = []
        for k in kids:
            b = box(k)
            h = b[3] - b[1]
            if area(b) <= 0:
                continue
            # Rows are short; a full-height child is a stack, not a row.
            if h >= (parent_box[3] - parent_box[1]) * 0.75:
                continue
            sized.append((b, k))
        if len(sized) < 2:
            continue
        rows = []
        for b, k in sorted(sized, key=lambda kb: (kb[0][1] + kb[0][3]) / 2.0):
            centre = (b[1] + b[3]) / 2.0
            placed = False
            for row in rows:
                if abs(row["centre"] - centre) <= 8.0:
                    row["items"].append((centre, k))
                    placed = True
                    break
            if not placed:
                rows.append({"centre": centre, "items": [(centre, k)]})
        for row in rows:
            if len(row["items"]) < 2:
                continue
            lo = min(c for c, _ in row["items"])
            hi = max(c for c, _ in row["items"])
            if hi - lo <= 3.0:
                continue
            names = ", ".join((k.get("key") or k.get("role") or "?") for _, k in row["items"])
            problems.append(("OFFGRID", f"{parent_path.rsplit('/', 1)[-1]}: {names} "
                                        f"centres {lo:.1f}..{hi:.1f}"))

    order = {"UNDER": 0, "TEXTFIT": 1, "OVERLAP": 2, "SIBOVER": 3,
             "BLEED": 4, "CLIP": 5, "TINY": 6, "OFFGRID": 7}
    problems.sort(key=lambda p: order[p[0]])
    print(f"{path} viewport={vp} nodes={len(els)} problems={len(problems)}")
    for kind, detail in problems:
        print(f"  {kind:8} {detail}")


if __name__ == "__main__":
    main()