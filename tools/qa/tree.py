import json
import sys

path = sys.argv[1] if len(sys.argv) > 1 else "out/tree-overview.json"
with open(path, encoding="utf-8", errors="replace") as fh:
    data = json.load(fh)

nodes = data.get("elements") or data.get("nodes") or []
print(f"viewport={data.get('viewport')} nodes={len(nodes)}")

mode = sys.argv[2] if len(sys.argv) > 2 else "keys"

if mode == "keys":
    for n in nodes:
        if n.get("key"):
            r = n["rect"]
            print(
                f"{n['key']:<18} [{r[0]:7.1f},{r[1]:7.1f} {r[2]:6.1f}x{r[3]:6.1f}] "
                f"{n.get('role')}"
            )
elif mode == "text":
    for n in nodes:
        if n.get("role") == "text":
            r = n["rect"]
            txt = n.get("text", "")
            print(f"[{r[0]:6.1f},{r[1]:6.1f} {r[2]:6.1f}x{r[3]:5.1f}] h={r[3]:5.1f} {txt}")
elif mode == "overflow":
    vw, vh = data["viewport"]
    for n in nodes:
        r = n["rect"]
        if r[0] < -0.5 or r[1] < -0.5 or r[0] + r[2] > vw + 0.5:
            print(
                f"OUT {n.get('key') or n.get('role'):<16} path={n['path']} "
                f"[{r[0]:.1f},{r[1]:.1f} {r[2]:.1f}x{r[3]:.1f}]"
            )
elif mode == "squash":
    for n in nodes:
        if n.get("role") == "text":
            r = n["rect"]
            if r[3] < 13.0 and n.get("text", "").strip():
                print(f"SQ [{r[0]:6.1f},{r[1]:6.1f} h={r[3]:5.1f}] {n['text']}")
elif mode == "bottom":
    page = next((n for n in nodes if n.get("key", "").startswith("page-")), None)
    if not page:
        print("no page node")
    else:
        px, py, pw, ph = page["rect"]
        inner = [
            n for n in nodes
            if n["rect"][1] >= py - 0.5
            and not n["path"].endswith(str(page["path"]).split("/")[-1]) is None
        ]
        deepest = max(
            (n["rect"][1] + n["rect"][3] for n in nodes
             if n["path"].startswith(page["path"] + "/")),
            default=py,
        )
        print(
            f"page={page['key']} y={py:.1f} h={ph:.1f} "
            f"content_bottom={deepest:.1f} overflow={deepest - (py + ph):.1f}"
        )