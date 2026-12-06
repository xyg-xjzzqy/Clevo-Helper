# 界面自检工具（headless）

这套脚本把面板渲染成 tree/PNG 再静态审计，用来在不开窗口、不碰真实硬件的前提下
发现布局问题。`--mock` 会注入完整的模拟硬件，所以渲染出来的界面和最全的机器一致。

## 一条命令跑完全部场景

```powershell
powershell -File tools\qa\run-audit.ps1              # 需要先 cargo build -p clevo-app
powershell -File tools\qa\run-audit.ps1 -Scene dust  # 只跑一个场景
```

输出落在 `out/qa/`（已被 `.gitignore` 忽略）：每个场景一份 `tree-*.json`、`*-*.png`，
以及逐场景的 `problems=N` 汇总行。任何场景 `problems>0` 时脚本以 1 退出，可直接挂 CI。

## 单个场景手工跑

```powershell
.\target\debug\clevo-app.exe --mock --scene cooling --size 400x640 `
    --tree out\qa\tree-cooling.json --snap out\qa\shot-cooling.png
python tools/qa/audit.py  out\qa\tree-cooling.json out\qa\shot-cooling.png
python tools\qa\strict.py out\qa\tree-cooling.json
```

`--size` 必须显式给，否则 rune 用默认 880×620，审出来的结论和面板无关。

## 各脚本管什么

| 脚本 | 检查 |
| --- | --- |
| `audit.py` | 结构：`BLEED` 画出父盒、`CLIP` 超出裁剪、`OVERLAP` 可交互元素重叠、`SIBOVER` 兄弟重叠、`TEXTFIT`/`TINY` 文字比盒子宽/高、`OFFGRID` 同排元素中心不齐 |
| `strict.py` | 可达性与对比度：`FOCUS` 每个可交互元素都能 Tab 到、`TARGET` 命中区 ≥ 20×20、`CONTRAST` 按 WCAG AA 算前景与最近不透明父底色 |
| `inkfit.py` | 像素级复核：走渲染出的 PNG，看字形的墨迹是否越出布局盒（rune 默认不换行，tree 只报盒子） |
| `tree.py` | 打印 tree 结构（`keys` / `text` / `rect` 三种视图），排查单个控件时用 |

## 14 个场景

`overview`、`performance`、`cooling`、`lighting`、`devices`、`settings`、
`dark`、`dark-overview`、`limited`、`limited-cooling`、`limited-lighting`、
`limited-overview`、`mux-pending`、`dust`

前 6 个是六个页面；`dark*` 走深色主题；`limited*` 把硬件能力降级成「只有基础 EC」
的机器（验证控件该藏的都藏了）；`mux-pending` 是切换显卡模式后的等待态；
`dust` 是除尘倒计时中。

## 依赖

Python 3 + Pillow（只有 `inkfit.py` 需要）。Windows 上别忘 `$env:PYTHONIOENCODING='utf-8'`，
否则中文节点名在控制台会乱码。