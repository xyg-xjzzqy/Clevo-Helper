# 本地脚本（可选）

这三个 `.cmd` 是给「把 release 装进 `C:\Program Files` 当常驻工具用」的本地辅助脚本，
不是构建流程的一部分。全部按 **GBK（cp936）** 保存——cmd 用 cp936 读脚本，UTF-8 会乱码。

| 脚本 | 作用 |
| --- | --- |
| `启动 Clevo Helper.cmd` | 用 `explorer.exe` 代启 `target\release\clevo-app.exe`（找不到时回退 `target\rel2\release`）。交棒给资源管理器后，面板的父进程不是终端，终端关掉不会连带杀掉它 |
| `重启到新版.cmd` | 自提权 → 结束旧进程 → 备份为 `.bak` → 复制到 `INSTALL_DIR` → 用 `explorer.exe` 启动。装到别处就改文件顶部的 `INSTALL_DIR` |
| `退出 Clevo Helper.cmd` | 自提权后 `taskkill` 掉面板与热键守护进程 |

想手工来也可以，等价于：

```powershell
cargo build --release -p clevo-app
copy target\release\clevo-app.exe "$env:ProgramFiles\ClevoControlPanel-v2.0.1\"   # 目录按需改
explorer.exe "$env:ProgramFiles\ClevoControlPanel-v2.0.1\clevo-app.exe"
```

开机自启不需要这些脚本：在设置页打开「登录时启动」，应用会注册带 `--minimized` 的最高权限计划任务，
登录后只在托盘后台运行。