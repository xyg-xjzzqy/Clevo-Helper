"""Strict UI audit: focus reachability, hit-target size, text contrast.

Usage:
    python out/strict.py out/tree-<scene>.json [--verbose]

Checks, all derived from the headless element tree (fill/color are sRGB hex):
  FOCUS     every keyed interactive element must be focusable (Tab + Enter)
  TARGET    interactive hit area smaller than 20x20 logical px
  CONTRAST  text colour against its nearest opaque ancestor fill, WCAG AA
"""

import json
import sys

INTERACTIVE_ROLES = {"button", "switch", "tab", "checkbox", "radio", "link", "menuitem"}
MIN_TARGET = 20.0


def parse_hex(value):
    """'#rrggbbaa' -> (r, g, b, a) with a as 0..1."""
    if not value or not value.startswith("#") or len(value) < 7:
        return (0, 0, 0, 0.0)
    r = int(value[1:3], 16)
    g = int(value[3:5], 16)
    b = int(value[5:7], 16)
    a = int(value[7:9], 16) / 255.0 if len(value) >= 9 else 1.0
    return (r, g, b, a)


def over(top, bottom):
    """Source-over compositing of two straight-alpha colours."""
    tr, tg, tb, ta = top
    br, bg, bb, ba = bottom
    a = ta + ba * (1.0 - ta)
    if a <= 0.0:
        return (0.0, 0.0, 0.0, 0.0)
    return (
        (tr * ta + br * ba * (1.0 - ta)) / a,
        (tg * ta + bg * ba * (1.0 - ta)) / a,
        (tb * ta + bb * ba * (1.0 - ta)) / a,
        a,
    )


def luminance(rgb):
    def channel(c):
        c = c / 255.0
        return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4

    r, g, b = (channel(v) for v in rgb[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(fg, bg):
    l1, l2 = luminance(fg), luminance(bg)
    if l1 < l2:
        l1, l2 = l2, l1
    return (l1 + 0.05) / (l2 + 0.05)


def build_parent_map(elements):
    by_path = {e["path"]: e for e in elements}
    parent = {}
    for path in by_path:
        if "/" in path:
            parent[path] = path.rsplit("/", 1)[0]
    return by_path, parent


def background_of(path, by_path, parent, fallback):
    """Nearest ancestor (or self) fill with alpha > 0.5, composited in order."""
    chain = []
    cursor = path
    while cursor in by_path:
        chain.append(by_path[cursor])
        cursor = parent.get(cursor)
    chain.reverse()
    composite = fallback
    for node in chain:
        fill = parse_hex(node.get("fill", "#00000000"))
        if fill[3] > 0.0:
            composite = over(fill, composite)
    return composite


def main():
    path = sys.argv[1]
    verbose = "--verbose" in sys.argv
    with open(path, encoding="utf-8") as handle:
        tree = json.load(handle)
    elements = tree["elements"]
    by_path, parent = build_parent_map(elements)
    window_fill = over((32, 32, 32, 1.0), (0, 0, 0, 0)) if False else (243.0, 243.0, 243.0, 1.0)
    root = by_path.get("rune-frame")
    if root:
        fill = parse_hex(root.get("fill", "#00000000"))
        if fill[3] > 0.5:
            window_fill = fill

    problems = []
    interactive = 0
    seen_keys = {}
    for node in elements:
        role = node.get("role", "")
        key = node.get("key", "")
        rect = node.get("rect") or [0, 0, 0, 0]
        width, height = rect[2], rect[3]

        if key:
            seen_keys.setdefault(key, 0)
            seen_keys[key] += 1

        if role in INTERACTIVE_ROLES and key:
            interactive += 1
            if not node.get("focusable"):
                problems.append(("FOCUS", f"{key} [{role}] is not focusable"))
            if width < MIN_TARGET or height < MIN_TARGET:
                problems.append(
                    ("TARGET", f"{key} [{role}] hit area {width:.1f}x{height:.1f} < {MIN_TARGET}")
                )

        if role == "text" and node.get("text", "").strip():
            fg = parse_hex(node.get("color", "#000000ff"))
            if fg[3] < 0.5:
                problems.append(
                    (
                        "LOWALPHA",
                        f"'{node.get('text', '')[:28]}' drawn at {fg[3]:.2f} alpha "
                        f"(informative text needs an opaque token)",
                    )
                )
            bg = background_of(node["path"], by_path, parent, window_fill)
            effective = over(fg, bg)
            ratio = contrast(effective, bg)
            style = node.get("textStyle") or {}
            size = style.get("size", 13.0)
            weight = style.get("weight", 400.0)
            large = size >= 18.66 and weight >= 700 or size >= 24.0
            need = 3.0 if large else 4.5
            if ratio + 1e-6 < need:
                problems.append(
                    (
                        "CONTRAST",
                        f"'{node.get('text', '')[:28]}' {ratio:.2f}:1 < {need}:1 "
                        f"(fg {node.get('color')} on {tuple(round(v) for v in bg[:3])})",
                    )
                )

    print(f"{path}: {len(elements)} nodes, {interactive} interactive, {len(problems)} problem(s)")
    for kind, detail in problems:
        print(f"  {kind:9} {detail}")
    for key, count in sorted(seen_keys.items()):
        if count > 1:
            print(f"  DUPLICATE {key} appears {count} times")
    if verbose:
        for node in elements:
            if node.get("role") in INTERACTIVE_ROLES and node.get("key"):
                print(
                    f"    {node['key']:22} {node['role']:8} "
                    f"{node['rect'][2]:6.1f}x{node['rect'][3]:5.1f} focusable={node.get('focusable')}"
                )


if __name__ == "__main__":
    main()