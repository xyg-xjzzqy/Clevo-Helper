<div align="center">

# Clevo Helper

**轻量级蓝天（Clevo）模具硬件控制工具 · Rust + GPU 原生 Windows 11 Fluent 界面**

[![Rust](https://img.shields.io/badge/Rust-2024_Edition-orange?logo=rust)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-Rune_GPU_(Fluent_%2F_Mica)-38bdf8)](https://github.com/anomalyco/rune)
[![Platform](https://img.shields.io/badge/Platform-Windows_10%2F11_x64-0078d4?logo=windows)](https://www.microsoft.com/windows)
[![License: MIT](https://img.shields.io/badge/License-MIT-22c55e.svg)](LICENSE)
[![CI](https://github.com/xyg-xjzzqy/Clevo-Helper/actions/workflows/ci.yml/badge.svg)](https://github.com/xyg-xjzzqy/Clevo-Helper/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/xyg-xjzzqy/Clevo-Helper/total?color=38bdf8)](https://github.com/xyg-xjzzqy/Clevo-Helper/releases)

替代笨重的 UWP 原厂 Control Center —— 单文件约 **29 MB**，毫秒级冷启动，直接通过 `InsydeDCHU` / `ACPI` / `Win32` 控制硬件 EC。

形态与 G-Helper 一致：**400 × 640 的常驻小面板，吸附在工作区右下角**，单击托盘图标弹出、再点收起，关闭按钮只把面板收进托盘；界面沿用 Windows 11「设置」的视觉语言，并按机型实际能力裁剪功能。

</div>

---

## 界面预览

> 窗口固定 400 × 640，吸附在工作区右下角（任务栏之上），以下为各页实机渲染。

<table>
  <tr>
    <td align="center"><b>🏠 概览</b><br><img src="docs/preview-overview.png" alt="概览" width="270"/></td>
    <td align="center"><b>⚡ 性能与风扇</b><br><img src="docs/preview-performance.png" alt="性能模式" width="270"/></td>
    <td align="center"><b>🌀 散热与除尘</b><br><img src="docs/preview-cooling.png" alt="散热与风扇" width="270"/></td>
  </tr>
  <tr>
    <td align="center"><b>⌨️ 键盘灯效</b><br><img src="docs/preview-lighting.png" alt="键盘灯效" width="270"/></td>
    <td align="center"><b>💻 设备与电池</b><br><img src="docs/preview-devices.png" alt="设备管理" width="270"/></td>
    <td align="center"><b>⚙️ 设置</b><br><img src="docs/preview-settings.png" alt="系统设置" width="270"/></td>
  </tr>
  <tr>
    <td align="center"><b>🌙 深色主题（#202020）</b><br><img src="docs/preview-dark.png" alt="深色模式" width="270"/></td>
    <td align="center"><b>🚫 能力门控</b><br><img src="docs/preview-limited.png" alt="能力门控" width="270"/></td>
    <td align="center"><b>📺 屏幕提示（OSD）</b><br><img src="docs/preview-osd.png" alt="屏幕提示条" width="270"/></td>
  </tr>
</table>

---

## 核心特性

### 0. 面板形态与操作闭环

- **右下角常驻面板**：400 × 640 固定尺寸、不可缩放，启动与每次从托盘唤回都会重新吸附到工作区右下角。rune 自带的贴边定位按**显示器全尺寸**算，会被任务栏压住约 32px，所以最后一步改走 Win32 `SPI_GETWORKAREA`（工作区，已排除任务栏）+ `SetWindowPos` 落到 `(右-宽-16, 底-高-16)`，并带 80/240/600ms 三次重试，应对首帧尺寸未定与 DPI 切换。
- **托盘单击开合**：左键点托盘图标弹出面板，再点一次收起。
- **托盘右键菜单 = 不打开面板也能一把梭**：三个快捷档位（静音 / 平衡 / 狂暴）、原厂四档性能模式、三种风扇策略、Turbo 强冷、风扇除尘、键盘背光、护眼滤镜、屏幕提示条开关、退出，全部带勾选态。勾选态由 `TraySig`（模式 + 风扇 + 档位 + 强冷 + 除尘 + OSD + 背光 + 护眼）整体比较决定是否重建菜单——少比一项就会出现「菜单勾选和实际状态不一致」的假象；每次重建都写一行 `tray menu: mode=… fan=… preset=…` 到启动日志，方便事后核对。
- **自绘标题栏**：34px 标题条自己画最小化 / 关闭按钮（关闭 = 收进托盘，可关掉这个行为改成真退出）；整条可拖动、支持贴边与 Aero Snap。垂直居中统一用 flex 的 `center_y()`——rune 的 `align_y()` 只作用于文本字形，用错会让标题条里的徽章、按钮整体错位。
- **开了就必须能关**：所有一次性动作都有进行中状态与停止入口——风扇除尘是「开始除尘 → 运行中 xx 秒 + 停止 → 到时自动结束」，不再是按下去就没下文的单按钮；强冷、熔断、背光、触控板、电池限充、护眼滤镜同理，全部可逆。
- **退出必须收尾**：托盘退出、标题栏关闭（非托盘模式）、右键退出都会触发 `App::on_close`，停掉还在跑的除尘程序、解除熔断强冷、把护眼滤镜的 gamma 表还原为直通——这三样都是进程退出后系统不会自己复原的东西。
- **开关状态要留得住**：高温熔断开关、强调色、开机除尘、OSD 开关、风扇曲线、放电诊断起点、色温与护眼等级都写进 `%APPDATA%\ClevoControlPanel\config.json`（先写 `.json.tmp` 再 rename，避免断电留下半截 JSON；解析时剥掉 UTF-8 BOM）。
- **登录自启走计划任务，不走注册表 Run**：面板带 `requireAdministrator` 清单（要直写 EC），注册表 Run 项在登录时由资源管理器以普通权限拉起，提权这一步会被挡掉——现象就是「重启后程序根本没启动」。现在注册**登录触发的计划任务**（`Clevo Helper`，`RunLevel=HighestAvailable`、`InteractiveToken`、延迟 20 秒），任务计划程序用完整管理员令牌在用户会话里启动，不弹 UAC；同时把 `DisallowStartIfOnBatteries / StopIfGoingOnBatteries` 置为 `false`（默认是 `true`，**笔记本用电池开机时任务会被直接跳过**），`ExecutionTimeLimit=PT0S` 保证常驻不被 3 天超时结束。任务 XML 必须写成 **UTF-16 + BOM**，UTF-8 会被 `schtasks` 拒绝。
- **登录后只在托盘里待着，不弹面板**：任务动作带 `--minimized`，面板以 `App::windowless()` 起动——不建窗口、不抢焦点，常驻内存约 20 MB；点托盘图标、按 `Ctrl+Q`、或再运行一次 exe 才会真正建窗，并且建好第一帧就吸附到右下角（补 20 轮 × 150 ms 重试，避免 rune 先把窗口摆在左上角再飞过来）。
- **登录那一刻不做重采样**：存储服务、WMI 性能计数器、`powercfg /batteryreport` 合计一秒多的开销，在 `--minimized` 起动时全部推后到第一次显示（日志里只有 `tray menu` 与 `event loop start`）；普通启动也不会重复采两轮——是否补采由「windowless 起」这个标记决定，而不是用 `!was_visible` 判断（窗口本来就是先建好再显示）。
- **被别人「连坐」关闭的问题已经处理掉**：从终端、构建脚本或自动化宿主（PowerShell / cmd / Windows Terminal / node / python…）启动时，面板是对方的子进程，对方一退出——尤其是「关掉就把整棵子进程树杀掉」的宿主——面板会跟着消失。现在启动早期查一次父进程（`parent_process()` 走 Toolhelp 快照，`is_killer_host()` 判定终端类宿主，`in_killer_job()` 再看有没有 `KILL_ON_JOB_CLOSE` 的作业对象），命中就把自己交给 `explorer.exe` 重新拉起一份、自己退出：新进程父进程是资源管理器，之后谁退出都不影响它。资源管理器双击、开始菜单快捷方式、登录计划任务（父进程是 `svchost`）都不触发换手，正常使用路径没有多余重启。
- **收进托盘也在刷新温度**：托盘期采样本来就没停（节拍只是从 100 ms 放宽到 250 ms、遥测 2 秒一次），但以前不把结果写进状态——面板里显示的仍是收起那一刻的温度，最长 45 点的温度曲线在托盘期会留一段平地，唤回的第一帧也是旧数字。现在托盘分支走 `apply_hidden_telemetry()`：只更新遥测与曲线，不碰 `cpu_load / ram / battery`（那几项归可见态采样，写 0 会让唤回第一帧显示成 0%），并用 `update_if` 返回 `false` 阻止重建视图树——托盘期仍然只有 2–3% 单核、两三个 MB 工作集。现场排查用 `--temp-trace=PATH`（每拍一行 `vis_rune/vis_win32/applied/state`）与 `CLEVO_PANEL_TEST=hide-show`（每 12 秒自动收起/唤回一次）。
- **睡醒之后和 EC 对一次账**：睡眠期间 EC 会被固件、原厂服务或 Fn 键改掉——模式回到默认、强冷被撤、背光关掉、充电上限被清、除尘被留在「跑着」的状态。面板以前一直拿着睡前的值，界面说「性能 + 强冷开着」而风扇其实在自动档，比不显示更糟。现在节拍线程用**墙钟**测间隔（QPC 在部分机器进 S3 后不前进，用它量出来和没睡一样），一次跳 20 秒以上判定刚醒，随即把模式、风扇策略与偏移、强冷、背光、充电上限、触摸板逐项读回并写成用户选的那样；除尘无条件先停一次，熔断在跑时不去抢它的强冷。真的补了设置才弹提示条（标题「已从睡眠唤醒」，详情逐项列出改了什么），读回来一致就只写状态条不打扰。排查用 `--resume-probe` 与 `--resume-probe drift`（后者先把硬件故意改成「睡醒后被重置」的样子再对账，是可复现的替身）。

### 1. 概览页（G-Helper 式一眼控制）

- **设备卡**：机型 + 电池状态 + EC 通信通道徽章（实机 online / 模拟模式）。
- **快捷档位**：静音（安静 + 静音风扇）/ 平衡（娱乐 + 自动风扇）/ 狂暴（性能 + 最大风扇）。原厂把「模式」和「风扇」拆成两个控件，单独点很容易点出「性能模式 + 静音风扇」这种互相打架的组合；这三个档位成对下发并把转速加成归零，当前组合命中的档位自动高亮，手动调到不配套时提示「当前组合是手动调出来的」。
- **四档性能模式**：安静 / 省电 / 娱乐 / 性能就地切换，即时写 EC。
- **实时磁贴**：CPU 温度、GPU 温度、风扇转速、内存占用，附带进度条与强调色语义。
- **常用开关**：强冷模式、高温熔断、键盘背光、一键除尘。
- **设备信息**：机型、通信通道、风扇控制链、屏确认。
- **常驻状态条**：CPU / GPU / 风扇 / 负载 / 除尘倒计时 / 熔断 / 当前模式，切到任何页面都在。
- **屏幕提示（OSD）**：换性能模式、换风扇策略、开关强冷、调背光、启停除尘、改电池充电上限、切刷新率、切显卡模式，以及后台自己触发的高温熔断，都会在屏幕下方居中弹出 306×78 的提示条（图标 + 标题 + 详情），1.8 秒后自动收起。它是独立的置顶 overlay 窗口，不吃焦点、不抢键盘，面板收在托盘里也照样弹；同一句提示连点只刷新不重建。设置页有总开关，关掉后完全静默（`osd_enabled` 随配置持久化）。

### 2. 性能与散热

- **性能模式**：四档切换，每档独立记忆上次的风扇策略与偏移量。
- **风扇调节**：自动 / 最大 / 静音 / 无噪四档策略，`0%–100%` 转速加成偏移（步进 10%，带「恢复出厂」）。手动改策略会先清掉强冷覆盖，避免两个控件互相打架。
- **自定义风扇曲线（可拖点）**：对标原厂的曲线编辑器，5 个点直接拖动——横向改温度、纵向改占空比，松手即写入并持久化。打开「曲线接管风扇」后面板按**最小核心温度**每秒查表算目标占空比并下发（3% 死区，避免频繁写 EC）；强冷、除尘、熔断占用风扇时曲线主动让路，结束后接回。手动调偏移会关闭曲线，保证同一时刻只有一个写入者。托盘状态下曲线照样工作。
- **风扇除尘**：开始 / 停止 + 剩余秒数倒计时，60 秒后自动收尾并提示（单条 EC 命令）。除尘运行中切风扇策略或强冷会先结束除尘，不会出现两个覆盖同时抢风扇。
- **开机自动除尘**：对标原厂「防尘风扇调动程序」，可选登录即自动跑一次除尘（同样 60 秒到时自收），配置随面板持久化。
- **高温应急熔断**：后台持续监测温度，CPU ≥ 94 °C 或 GPU ≥ 86 °C 连续 4 秒自动开启强冷，降温后自动恢复；熔断生效时散热页顶部出现醒目标幅。

  熔断的解除阈值是 **CPU ≤ 88 °C 且 GPU ≤ 80 °C 持续 3 秒**——比触发阈值低 6 ℃。写得太严（例如 92 ℃）会在笔记本 84–88 °C 的空闲温度里永远退不出熔断，表现就是「风扇一直满载、关不掉」。

### 3. 键盘灯效引擎

- **16 色预设 + 自定义 RGB**：16 色常用预设 + `R / G / B` 三通道或 `#RRGGBB` 实时调色，配合键盘剪影预览；色板自动折行，不会横向溢出。
- **动态灯效**：常亮 / 呼吸 / 闪烁 / 波浪 / 渐变，由后台线程按 5 FPS 驱动颜色帧（托盘里 2 FPS），速度与 4 档亮度可调；调速度 / 颜色 / 亮度会自动点亮背光，不会出现「改了数字但灯没反应」。
- **分区上色**：全体键盘 / 左区 / 中区 / 右区 / 光条 / 标志，逐区独立上色，色板跟随当前选中的分区（原厂「局部键盘」页的等价功能）。
- **引导灯效覆盖**：决定开机自检阶段继续沿用当前灯效，还是不用固件自带的引导动画（EC app setting `519`）。
- **纯键盘空闲自动休眠**：下发原厂 EC 休眠指令（`121:24`），并结合 Windows Raw Input 做纯键盘监听兜底（完全忽略鼠标移动/点击），到点自动熄灭、任意按键立刻唤醒。
- **键盘宏 / 快捷文本：不做**。原厂 Flexikey 的键盘宏、鼠标宏与文本输入依赖 HKFltr 内核过滤驱动（HKKbdFltr.sys / HKMouFltr.sys），面板坚持不引入驱动，也不注册 `Ctrl+Alt+数字` 之类的全局热键，只保留一个面板唤起键（默认 `Ctrl+Q`）。

### 4. 设备与显示增强

- **屏幕亮度**：内置屏背光直接走 WMI `WmiMonitorBrightnessMethods.WmiSetBrightness`（一次几毫秒），与系统设置里的亮度是同一个旋钮。`IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS` 在本机返回 `ERROR_NOT_SUPPORTED`，所以统一走 WMI；`Brightness` 必须用 `VT_UI1`、`Timeout` 必须 `VT_I4`，否则 WMI 报 `0x80041005`。
- **电池养护（FlexiCharger）**：支持 `80%` / `90%` / `100%` 停充上限，并带 `+/−` 步进的**起充阈值**（例如低于 60% 起充、充到 80% 停），减少浅充浅放。
- **功能键开关**：`Fn 锁定`、`禁用 Win 键`、`Win / Fn 互换`。
- **精确触控板 & 显卡输出（MUX）**：一键禁用触控板；显卡模式在集显 / 独显直连 / 混合输出 / 动态切换之间切，**按 EC 上报为可选的档位**（支持位图：第 `模式-1` 位）。MUX 写 BIOS 变量，面板会把「已提交、重启后生效」与「当前实际运行模式」分开展示，不会把未生效的选择当成已生效。
- **屏幕刷新率 & 护眼滤镜**：自动枚举屏幕原生刷新率（如 `60Hz` / `165Hz`）一键切换；另有 4 档护眼蓝光减弱滤镜。
- **色彩与系统外观**：色温 3000–10000K（与蓝光滤镜合成为同一张 gamma ramp，一次写入）、空闲关屏时间（`powercfg /change monitor-timeout-ac|dc`，可选从不 / 5 / 10 / 30 / 60 分）、Windows 深浅色模式切换（写 `Themes\Personalize` 并广播 `WM_SETTINGCHANGE`，打开的应用立即重绘）。
- **色彩配置文件（ICC/ICM）**：扫描 `C:\Windows\System32\spool\drivers\color`，把当前生效的配置做成 chip，点一下就切；支持多显示器 8 个节点、重新扫描与更新列表。写入走 `mscms` 的 WCS 关联而不是 `SetICMProfileW`——后者在 Win10/11 上直接返回失败；两个子类型（标准显示色彩模式 / RGB 工作空间）依次尝试，读完回显校验通过才算成功，所以「已切换」不是嘴上的，切换立即生效、立即能撤，不需要重启。
- **摄像头开关**：接管 Windows 隐私授权（`CapabilityAccessManager\ConsentStore\webcam`），关闭后应用拿不到画面，重新打开即恢复；只影响之后打开相机的应用，已在使用的不会被强行掐断。
- **实时功耗与电池状态**：每 3 秒查一次 `root\WMI BatteryStatus`，显示当前充放电功率（如 `24.4 W 充电` / `18.2 W 放电`）、电池余量与电压；数值不变时不触发界面重建。
- **内存资讯**：走 `Win32_PhysicalMemory`，列出每条内存的槽位、厂商、料号、容量、实际频率与标称频率（未跑满时显示「4800 MT/s（标称 5600）」这类对照），并提供手动刷新按钮。只读，不做超频写操作；WMI 对 64 位 `Capacity` 可能返回 BSTR，解析时按字符串兜底，否则会把内存条整条跳过。
- **存储**：本地卷（盘符、卷标、剩余 / 总量、已用百分比，≥85% 标黄）与物理磁盘（型号、容量、固态 · NVMe 这类介质与总线）。`MSFT_PhysicalDisk` 首次唤醒要 600 ms 以上，所以只在进设备页 / 点「重新获取」时后台采一次，不进常驻节拍；存储服务查不到就只显示 `Win32_DiskDrive` 的接口类型，不硬猜固态还是机械。
- **处理器与显卡**：走 `Win32_Processor` / `Win32_VideoController`，显示 CPU 型号、核/线程、当前频率与标称频率、L2/L3 缓存，以及每块显卡的名称、驱动版本、显存与当前刷新率。CPU 频率 5 秒刷新一次，读数没变就不重画；远程控制软件的虚拟显示适配器只计数不占版面。显存这类可能超过 `i32::MAX` 的字段按无符号回转，否则 4 GB 会读成 0。
- **显卡实时占用**：显卡卡下方两行「GPU 负载 / 显存已用」，取自 `Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine`（按引擎利用率求和）与 `..._GPUAdapterMemory`。这两项用 WMI 性能计数器单次查询约 400 ms，所以**只在进设备页或点「重新获取」时采一次**，由后台线程完成，绝不放进 100 ms 的常驻节拍里——否则光这两行就会吃掉一整个核心。
- **电池放电诊断（Battery Refresh）**：开始后记录起点、临时放开充电上限（原厂若配了 FlexiCharger 的话），状态区显示「已运行 X 小时 Y 分钟」，24 小时提醒一次可以看结果；停止时立刻做一次电池报告抽取，健康度直接刷新。起点存进配置，进程重启后计时不断，也不会因为关了面板就悄悄结束诊断。
- **能力矩阵**：自动探测并展示主板型号、键盘类型（如 15 色背光机型）、RGB / 风扇 / 偏移量支持状态与通道连接方式；优先使用原厂驱动目录里的 `InsydeDCHU.dll`，写入被拒时回退到 `CLEVO_GET` WMI。
- **DLL 选择顺序**：同一台机器上可能同时存在两份 `InsydeDCHU.dll`，导出并不相同。驱动自带的那份（`DriverStore\...\InsydeDCHU.dll`）常见只导出 `SetDCHU_Data`；原厂 Control Center 目录下那份（`ControlCenter\DCHU\InsydeDCHU.dll`）还额外导出 `SetDCHU_DataEx`。显卡模式、电池充电区间、Fn 锁定这些「要求应答」的命令只能走 `SetDCHU_DataEx`，所以启动时按导出能力打分择优加载，而不是按路径先后加载。两份都没有 `SetDCHU_DataEx` 时，这些控件按不支持处理并隐藏——**不会**退化成用 `SetDCHU_Data` 盲写，因为那会对同类主板的充电上限等设置产生实际写入副作用。
- **能力门控**：不具备的能力（无背光键盘、无风扇偏移、无 MUX）会自动隐藏或置灰对应控件，不再出现「按了没反应」的按钮。

  <img src="docs/preview-limited.png" alt="能力门控：降级机型自动隐藏入口" width="420"/>

  上图是同一套界面在「无背光键盘 + 无风扇控制 + 无 MUX + 单刷新率」机型上的渲染结果：电池上限、显卡输出、功能键开关、背光页整页入口都自动收起，只留下真正可用的项目。

### 5. 会记住的设置

主题、强调色、托盘常驻、熔断开关、开机除尘、OSD 开关、性能模式联动、风扇曲线、放电诊断起点、色温与护眼滤镜等级都会写入 `%APPDATA%\ClevoControlPanel\config.json`。

色温与护眼滤镜改的是显卡 gamma，进程退出时系统会还原，所以启动时会按配置重新贴一次（日志里是 `gamma: restored 5000K with blue-light level 2`；配置是默认值时不打这行）。

### 6. 界面排版规范（改 UI 前先看这条）

卡片内部所有行的左右内缩统一用 `CARD_PAD`（`crates/clevo-app/src/views.rs` 顶部，12px），页面容器也是 12px，所以正文左缘恒为 24px、chip 内文 32px、分区标题 12px、状态条 10px。

- 卡片本身**不加**内边距，由里面的行各自 `.padding(CARD_PAD)`；不要在卡片里再套一层卡片做分组，用 `divider(t)`。
- `switch_row` / `info_row` / `note_card` / `stacked_row` / `storage_row` 已经内建 CARD_PAD，直接用。
- 行内不再放装饰图标（会把标题推到正文右边，同一张卡出现两条左缘）；图标只放在卡头。
- 长描述一律 `.wrap()`、单行摘要 `.truncate()`——rune 文本默认不换行，长句子会按字形画出盒子外面，压住旁边的开关。

### 7. 交互必须"有始有终"

- 一次性动作（除尘、放电诊断）必须能停，并且**结束后把改过的设置还回去**：放电诊断开始时会临时放开充电上限，结束时（含重开面板后）会还原成原来的区间并提示。
- 开关一律按「用户意图」取反，不读 EC 读回值（读回有一帧延迟，会导致点了关不掉）：参考 `kb_switch_on()` / `toggle_kb_power()`。
- 每个按钮按下后必须在状态条出声，静默的按键是 bug；步进控件（亮度、音量类）每进一档都要报数，只有到边界时才说「已是最大 / 最小」。
- 屏幕提示条（OSD）可以被用户关掉，所以**不能把 OSD 当成唯一反馈**：模式、风扇策略这类动作也要在状态条留一句。
- 一次动作失败时不能假报成功：恢复风扇策略、撤掉强冷、清零转速加成失败都要把错误原文说出来。

### 8. 这一批修掉的真 bug（都带回归测试）

| 现象 | 真正的原因 | 现在的做法 |
| --- | --- | --- |
| 收进托盘后护眼滤镜被还原、熔断被撤 | `on_close` 不区分「收托盘」和「真退出」，一律跑退出收尾 | `AppState.quitting` 置位后才收尾，托盘收起不动任何硬件 |
| 点「刷新电池报告」界面卡半秒以上 | 两次 `powercfg /batteryreport` 跑在 UI 线程的 `update` 里 | 全部挪到后台线程，日志 `battery report: took N ms` |
| 强冷一直满载、关不掉 | 熔断解除阈值写成 CPU 92 / GPU 76，离触发值（94/86）只差 10 ℃，笔记本 84–88 ℃ 的空闲温度里永远退不出 | 解除阈值改为 CPU 88 / GPU 80（比触发低 6 ℃），空闲能正常回落 |
| 开机第一次点「显卡实时占用」永远是空的 | GPU 性能计数器实例在开机几秒内还没注册 | worker 里重试两次（间隔 1.2 s） |
| 无风扇机型托盘里还有「风扇：静音」 | 托盘菜单不参考硬件能力，点了只报错 | `TraySig.fan_control` 参与菜单构建，无风扇机型整组隐藏 |
| 断电后配置被重置、阈值全变默认 | 配置直接覆盖写，可能留下半截 JSON | 先写 `.json.tmp` 再 rename 替换 |
| 连点「重新获取」卡顿 | 每次点击都新起线程打 WMI / `powercfg` | 每个按需采样加「在飞」标志，busy 时不重复起 |
| 引导灯效开关明明开着却显示关 | 该状态只在灯效页点开时才读 | 面板每次从托盘唤回都补读一次 EC |
| 切模式成功了电源方案，处理器上限没生效界面却都说成成功 | 三件事只汇报成一个 bool | 逐项记账，状态条直接写「处理器上限未写入（原因）」 |
| 系统更新/清理工具删掉计划任务后，开机再也不启动，界面还显示「已开启」 | 只记任务在不在，没有记住用户的意图 | 配置里存 `auto_start_intent`（与「任务当前在不在」分离）；意图为开但任务缺失就重建并告知（日志 `autostart: task was missing, re-registered`），老配置从现有任务反推意图（`autostart: adopted intent from the existing task`） |
| 每次启动都跑两轮存储/电池/显卡采样（白花约 0.4–0.8 秒） | 「首次显示」用 `!was_visible` 判断，而普通启动的窗口本来就是先建好再显示 | 只有 `--minimized`（windowless 起）才标记欠一次补充采样 |
| 登录后自启会把面板弹出来抢焦点 | 任务动作只有 `<Command>`，没有 `<Arguments>` | 任务 XML 写入 `<Arguments>--minimized</Arguments>`，登录后只在托盘后台运行 |
| 放电诊断的 24 小时提醒每次重启都弹一遍 | `battery_refresh_noted` 只在内存里 | 落盘；新一轮诊断开始时清掉标记 |
| **`--mock` 渲染 / 单元测试会把真实系统改掉** | 模拟硬件只保护了「不碰硬件」，护眼、色温、关屏、深色模式、电源方案、自启、原厂服务、摄像头全都真改——一次控件扫描就改了用户的 gamma | 统一 `simulated()` 闸门，全部改成只更新内部状态并注明「（模拟）」；有单测 + 注册表前后对比验证 |
| 联动成功一半时留下半截状态 | 只报错、不回滚 | 方案已换但上限/睿频失败时把方案切回原样，要么全成要么原样 |
| 从托盘唤起的窗口，按 `Ctrl+Q` 收不起来（再按一次又弹出来） | 开合判据用 rune 的 `is_visible()`，窗口刚被建出来时它还是 `false` | 改用 Win32 `IsWindowVisible`（`work_area::panel_on_screen()`）；必须同时判「宽度/高度像面板」和「真的可见」，否则会出现「按两次都收起」 |
| 面板常驻 CPU 17%，风扇灯效在后台也在写 EC | 键盘 RGB 10 FPS 逐帧下发，且托盘期照样轮询电池功率与 CPU 频率 | 降到 5 FPS（托盘 2 FPS）+ 同帧去重；托盘期停采电池功率与 CPU 频率、唤回时补采；收起时 trim 一次内存 |
| **关掉启动它的那个程序，面板也一起消失** | 面板是那个程序的子进程，对方退出时 Windows 会把整棵子进程树清掉（终端、脚本宿主、自动化进程都这么干） | 启动时检测父进程（`is_killer_host()` + `in_killer_job()`），命中就交给 `explorer.exe` 重新拉起并自退；回归测试 `the_hosts_that_kill_their_children_are_known` |
| 睡眠醒来后界面说「强冷开着」，风扇其实在自动档；充电上限、背光也被悄悄重置 | 面板只在启动时读一次 EC，睡眠期间固件/原厂服务改掉的状态没人发现 | 节拍线程用墙钟间隔判睡醒（≥20 s），醒来逐项读回并把用户意图写回；除尘无条件先停；有改动才弹提示条；回归测试 `a_wake_up_puts_the_user_choices_back_on_the_hardware`、`a_long_clock_jump_is_treated_as_a_wake_up` |
| 排查开关（`--resume-probe` 等）跑出来是空文件 | 诊断运行也被「交接给资源管理器」逻辑接走了，输出跟着新进程跑掉 | `is_probe_run()` 让一次性诊断开关跳过换手 |
| **收进托盘一阵子再唤回，温度还是收起时的数字，曲线中间一段平的** | 托盘期采样在跑，但快照只推给可见态（`apply_telemetry_snapshot`），状态里的温度与 `temp_history` 停在收起那一刻 | 新增 `apply_hidden_telemetry()`：只更新遥测与曲线、不动负载类字段，配 `update_if` 返回 `false` 不重建视图树；回归测试 `hidden_telemetry_refreshes_temps_without_zeroing_the_load`；托盘期实测 3.06% 单核 / 2.6–5.8 MB |
| 色彩配置文件徽标把卡片撑破 | 徽标直接显示 ICC 全名（`sRGB Color Space Profile.icm` 要 174px，位置只有 152px） | 徽标改走 `short_profile_name()`，与芯片用同一个缩法 |
| 设置页底部「Clevo Helper 2.0.1」压出卡片 | 版本号与右侧「退出程序」按钮挤在同一行，剩余只有 107px 而文本要 119px | 拆两行：「Clevo Helper」+「版本 x.y.z」 |

---

## Windows 11 一致的界面

- **Fluent 视觉骨架**：14px 大标题 + 32px 顶部标签条（选中项卡片式底纹 + 强调色文字）+ 单列卡片内容区，`#F3F3F3` / `#202020` 表面、白 / `#2B2B2B` 卡片、1px 发丝边框、8px 圆角，字体走 Segoe UI Variable。
- **Mica 材质**：通过 `WindowBackdrop::Mica` 让系统为窗口合成背景材质；卡片始终不透明，保证文字锐利。
- **色彩管线正确**：所有令牌以 sRGB 8bit 定义并在内部转换为渲染器要求的线性空间，深色模式不会发灰（`#202020` 就是 `#202020`）。
- **6 套系统强调色**：系统蓝 / 石板灰 / 青碧 / 紫罗兰 / 日落橙 / 薄荷，深浅主题各一套取值。
- **浅色 / 深色即时切换**，与系统深色模式的对比度对齐（正文 `#1B1B1B` / `#FFFFFF`，次要文字 `#5F5F5F` / `#A8A8A8`）。

---

## 低占用常驻

- **极低内存与全局唤醒键**：
  - 独立的轻量级热键守护进程（默认 `Ctrl + Q`，支持自定义任意组合键），最小化到托盘后也能随时唤醒或切换显示；点「退出」时同时清理守护进程，不残留后台进程。
  - 守护进程的互斥体是**抢锁重试**：安装脚本 `taskkill /F /IM clevo-app.exe` 之后旧守护可能还没退干净，新守护按 150 ms 重试若干次（最多 3 秒），抢到就接管并记 `daemon: took over after waiting for the old one`。早先版本抢不到就直接退出，结果「重装完新版后热键整段失效」，只剩一个面板单进程；现在重装后应当恒为两个进程（面板 + 守护），`Get-Process clevo-app` 可核对。
  - 隐藏到托盘后自动降低后台采样频率并调 `SetProcessWorkingSetSize` 释放冗余内存。
- **实测占用（本机 2560×1440 / i7-12650H，面板可见 + 灯效运行）**：

  | 状态 | CPU（单核折算） | 工作集 |
  | --- | --- | --- |
  | 面板可见（稳态） | 约 4.5% | 104 MB |
  | 收进托盘 | 约 2.1% | 2.3–5.2 MB |

  同一台机器在「灯效 10 FPS + 托盘期照常采电池功率/CPU 频率」的老版本是 **17.3%**，本轮改动把它压到 4.5%（可见）/ 2.1%（托盘）。
  其中占比最大的一项仍是 EC 遥测本身：`InsydeDCHU` 的 `GetDCHU_Data_Buffer(12)` 单次约 48 ms（驱动内部固定开销，非我们的代码），1 Hz 采样约 5% 单核。若要再降，只能放缓采样率，代价是温度曲线变钝、熔断确认变慢，因此保留 1 Hz（可见）/ 0.5 Hz（托盘）。
- **已经做掉的节流**（都不改变功能观感）：
  - 节拍自适应：可见 100 ms / 托盘 250 ms，且所有周期任务用「累计计时」，托盘期不会把 1 Hz 拖成 2.5 s。
  - 除尘用 `update_if`：没有正在跑的除尘时返回 `false`，元素树不重建、不重绘。
  - 面板隐藏时不再把遥测推进界面状态（只喂给熔断判定）；重新显示时立刻补采一次，不会看到托盘期的旧数字。
  - 键盘灯效动画：硬件写 5 FPS（可见）/ 2 FPS（托盘），界面预览最高 5 FPS；同一帧不重复下发 EC（`last_rgb` 去重）——原来 10 FPS 逐帧写 EC，每帧一次 30–40 ms 的驱动调用，是面板可见时最大的一笔开销。
  - 托盘期不采「只在打开面板时才有意义」的数据：电池功率（WMI）与 CPU 实时频率都只在窗口可见时跑，唤回时立刻补采一次，所以打开就有数字、不用等 3–5 秒。
  - 收起到托盘时调 `SetProcessWorkingSetSize` 一次：104 MB → 2.3 MB（关掉窗口本身不会归还堆）。
  - 窗口失焦时动画降到 30 FPS（`unfocused_fps(30.0)`），空闲时为零绘制。
  - 慢查询一律移出 UI 与节拍线程：显卡占用（WMI 性能计数器，单次约 400 ms）与电池报告（`powercfg /batteryreport`，约 1 s）都走「tick 派后台线程 → 回写状态」，只在进设备页、点「重新获取」或唤醒时各采一次。
  - 想自己复核开销：`$env:CLEVO_TICK_LOG='out\tick.log'` 后启动，每 20 拍写一行 `ticks / shown / work_ms / tele_ms`。采样类操作在 `startup.log` 里各留一行（`gpu load:` / `battery health:`），方便确认真的跑到了。
- **原厂服务接管**：支持检测并挂起/恢复 `CCDCHUService`，防止原厂后台服务覆盖当前的风扇与性能配置。
- **「开机没启动」怎么查**（启动链每一步都有落点，不用猜）：
  1. 看日志：`%LOCALAPPDATA%\ClevoHelper\startup.log`，每次启动写首行（启动时间、pid、命令行、是否 headless/minimized），单实例唤醒、事件循环、panic 也各写一行。日志里连 `launch` 都没有 → 任务没被执行；有 `launch` 没有 `event loop start` → 早期崩溃（panic 行会写明位置）。
  2. 查任务：`schtasks /Query /TN "Clevo Helper" /XML`，重点看 `RunLevel=HighestAvailable`、`DisallowStartIfOnBatteries=false`、`ExecutionTimeLimit=PT0S`。
  3. 查任务是否被系统挡掉：`任务计划程序 → 任务计划程序库 → Clevo Helper → 上次运行结果`，`0x41303` 表示从未运行、`0x41301` 表示正在运行。
  4. 手动按任务方式启动一次（等价于登录触发）：`schtasks /Run /TN "Clevo Helper"`。

---

## 原厂 Control Center 功能移植进度

对照原厂 Control Center 4.0（随 `CLEVOCO.FnhotkeysandOSD` 的 `mtlanguage.ini` 逐条核对），当前进度：

| 原厂功能 | 状态 |
| --- | --- |
| 性能四档（省电 / 娱乐 / 安静 / 性能） | ✅ 已实现 |
| 风扇策略、转速偏移、强冷、防尘 | ✅ 已实现（另加开机自动除尘） |
| 自定义风扇曲线（可拖点） | ✅ 已实现：5 点可拖曲线，按最小核心温度每秒查表下发占空比，配置持久化；强冷／除尘／熔断占用风扇时主动让路 |
| 显卡输出模式（集显 / 独显 / 混合 / 动态） | ✅ 已实现（按 EC 位图显示可选档位） |
| 键盘灯效、亮度、速度、空闲休眠 | ✅ 已实现 |
| 局部键盘上色（左／中／右／光条／标志） | ✅ 已实现 |
| 屏幕亮度（WMI 直调） | ✅ 已实现：`WmiSetBrightness`，一次几毫秒；`IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS` 在本机返回 `ERROR_NOT_SUPPORTED`，故走 WMI |
| 显卡频率 / 功耗（nvidia-smi 类） | ✅ 已实现：与 GPU 负载同一趟按需采（35–50 ms）；NVAPI 的 `GetPstates20` 在笔记本上被驱动锁住 |
| 耳机阻抗 / USB PD 相容等级 | ❌ 未暴露：只读扫过 DCHU 的 buffer 命令 0–159 与 app settings 全部页，没有能与这两项对应且可验证的单元格，不做猜测性开关 |
| 覆盖引导效果 | ✅ 已实现 |
| FlexiCharger 充停阈值 | ✅ 已实现（含起充阈值步进） |
| Fn 锁定 / Win 锁定 / Win-Fn 互换 / 触控板 | ✅ 已实现 |
| 刷新率、蓝光滤镜 | ✅ 已实现 |
| 色温、关屏时间、系统深色模式 | ✅ 已实现 |
| Windows 电源计划 + 电池健康报告 | ✅ 已实现 |
| 摄像头开关（Windows 隐私授权） | ✅ 已实现 |
| 实时功耗（Power Consumption Monitor） | ✅ 已实现：`BatteryStatus` 每 3 秒采样，显示充放功率、余量、电压 |
| 内存资讯（条数 / 槽位 / 频率 / 料号） | ✅ 已实现：走 `Win32_PhysicalMemory`，含实际 vs 标称频率对照 |
| 系统监控：CPU 型号 / 核线程 / 频率 / 缓存、GPU 资讯 | ✅ 已实现：`Win32_Processor` + `Win32_VideoController`，5 秒刷新，虚拟适配器只计数 |
| 电池放电诊断（Battery Refresh） | ✅ 已实现：记录起点、临时放开充电上限、显示已运行时长，停止时立刻重抽健康度 |
| 色彩配置文件（校色文件管理） | ✅ 已实现：扫描系统色彩目录，一键切换并读回校验 |
| 能力矩阵、通信通道诊断 | ✅ 已实现（原厂无此页） |
| CPU 频率上限（处理器状态上下限） | ✅ 已实现（powercfg 真旋钮，立即生效） |
| 屏幕提示条（OSD） | ✅ 已实现：底部居中 306×78 overlay，覆盖模式／风扇／强冷／背光／除尘／电池上限／刷新率／显卡模式／高温熔断，可整体关闭 |
| 睿频档位（PERFBOOSTMODE）与能效偏好（PERFEPP） | ✅ 已实现 |
| 固件功耗墙（PL1 / PL2 只读展示） | ✅ 已实现：读 EC `buffer 18` 的 `@8` / `@12`，性能页显示「长时墙 / 瞬时墙」，随档位自动变 |
| Fn 多媒体事件（ACPI 桥监听） | ✅ 已实现：打开 `\\?\ACPI#CLV0001#1#{86994c74-…}` 用 `IOCTL 0x322404` 注册 + `0x322408` 取事件，模式切换／风扇策略／背光增减／触控板等按键直接跟手，断开 10 秒自动重连 |
| 原厂事件日志 IPC（OutLog） | ✅ 已实现：切模式／风扇时向 `PowerBIOSServer_Out` 写 `clevocc30^101^n` / `clevofan^113^n`，供原厂 Fn OSD 等外部组件联动 |
| 电池历史（每日使用 / 满充容量趋势） | ✅ 已实现：解析 `powercfg /batteryreport`，设备页画插电／电池堆叠柱，标出满充容量与设计容量 |
| CPU 功耗墙 PL1/PL2 写入、XTU 倍频与电压 | ⏳ 待做：写 PL1/PL2 需要 MSR 或 XTU 服务（本机未装），面板只读展示不假称能改 |
| GPU 超频（核心 / 显存增量） | ⏳ 待做：本机 `nvapi64.dll` 能初始化、能枚举到 1 块 GPU，但 `NvAPI_GPU_GetPstates20` 在 0x100–0x1800 的所有结构尺寸 × 版本组合上都返回结构版本不兼容（笔记本 GPU 被驱动锁住超频） |
| 内存超频、DIMM 配置文件 | ⏳ 待做：超频必须在 BIOS 里做，面板只提供资讯 |
| Flexikey（键盘宏、快捷键、快速文本） | ❌ 不做：需要 HKFltr 内核过滤驱动，面板不引入驱动、不抢全局热键 |
| 快捷档位（静音 / 平衡 / 狂暴） | ✅ 模式 + 风扇 + 转速加成成对下发，命中即高亮 |
| 托盘快捷菜单（档位 / 模式 / 风扇 / 强冷 / 除尘 / OSD / 背光 / 护眼） | ✅ 不打开面板也能切，勾选态由 `TraySig` 整体比较重建 |

---

## 兼容性

> **早期项目说明**：本项目目前仍处于早期开发阶段，不同代际蓝天模具的 EC 协议、BIOS 与驱动差异较大，**暂不能完美兼容所有机型**。如果你急需适配其他型号，欢迎直接 Fork / 参考本仓库源码自行改造（也欢迎提 PR 贡献适配），或加入下方交流群反馈硬件探测信息一起完善。

- **适用平台**：蓝天（Clevo）模具及同平台贴牌机型（支持 `InsydeDCHU + AcpiBridge`、`CLEVO_GET` WMI 回退，启动自动请求管理员权限）。
- **已完美适配（实机验证通过）**：
  - **七彩虹（COLORFUL）隐星 P15 24H**（`i5-12450H + RTX 4060`）：性能模式、风扇策略与偏移、一键除尘、16 色预设 + 自定义 RGB 调色、纯键盘空闲自动休眠、触控板、屏幕刷新率与显卡 MUX 切换均已实机验证。
  - **七彩虹（COLORFUL）将星 X15 AT 23**（`COLORFUL X15 AT 23`，`KB 0x06` 15 色背光）：已通过 `InsydeDCHU + AcpiBridge` 实机验证背光、RGB、风扇与偏移控制。
- **部分兼容**：15 色背光键盘（`KB 0x06` / `0x16`）识别与灯效协议支持。
- **无硬件降级**：在非 Clevo 设备或未加载 `InsydeDCHU.dll` 时自动进入模拟模式（`--mock`），仅展示界面与交互，不会误写硬件。

---

## 构建与测试

### 环境要求

- Windows 10 / 11 x64
- Rust 工具链（Edition 2024，`x86_64-pc-windows-msvc`）
- 原厂 `InsydeDCHU.dll` 放置于运行目录或 `dist/InsydeDCHU.dll`（本仓库不分发 OEM 二进制文件）

```powershell
cargo build -p clevo-app            # debug（含 rune 的无头 tooling）
cargo test --workspace              # 单测 + 集成测试
cargo build --release -p clevo-app  # release（LTO），产物约 29 MB
```

界面外壳依赖 [`anomalyco/rune`](https://github.com/anomalyco/rune) 的 git 版本（`[patch.crates-io]` 里锁了 rev），首次构建会拉取该仓库。

---

## 排查手册

### 碰到「启动就闪退 / 0xC0000005」先看这里

DCHU 驱动**不认调用方给的缓冲长度**，会按自己的块大小整块读写：以前给 256 字节的缓冲去 `GetDCHU_Data_Buffer(18)`（读 PL1/PL2）时，驱动照样往后写，堆被踩坏，几百毫秒后在别处炸成 `0xC0000005 fault=0x60000`。

所以 `crates/clevo-core/src/native.rs` 里所有驱动调用一律按 `constants::DRIVER_SCRATCH_SIZE`（4096）分配，读完再把调用方要的那一段拷回去。自己加新的 DCHU 命令时，别用 `vec![0u8; 256]`。

启动失败时先看 `%LOCALAPPDATA%\ClevoHelper\startup.log`：里面有 `launch args`、`event loop start`、各后台线程的耗时，以及自带的崩溃过滤器写的 `FIRSTCHANCE` / `CRASH` 行（故障地址 + 所属模块）。

### 关掉某个程序后，Clevo Helper 也跟着消失

面板是「把它拉起来的那个进程」的子进程。终端、构建脚本、编辑器内嵌终端、自动化宿主退出时，Windows 会顺手清掉整棵子进程树，于是面板一起被杀。

现在面板在启动早期会自查（`parent_process()` / `is_killer_host()` / `in_killer_job()`），命中就交给资源管理器重新拉起一份并自退，父进程变成 `explorer.exe`，之后谁退出都不影响它。日志里能看到依据：

```
relaunch: started by powershell.exe(6234) job=false, handing over to explorer (C:\…\clevo-app.exe)
relaunch: leaving this instance, the detached one takes over
```

想确认当下这份是谁启动的（父进程应当是 `explorer.exe` 或 `svchost.exe`）：

```powershell
Get-CimInstance Win32_Process -Filter "Name='clevo-app.exe'" |
  ForEach-Object { "$($_.ProcessId) ← " + (Get-Process -Id $_.ParentProcessId).ProcessName }
```

如果你是从 cmd / PowerShell 里手工启动的，看到 `powershell.exe ←` 说明它们还没交接完，等一两秒会变成 `explorer.exe ←`（原进程退出、父进程变成资源管理器）。

### 面板跑到屏幕外 / 只剩一个小角

面板的落点由 `work_area::dock_panel` 用 Win32 工作区算（`crates/clevo-app/src/main.rs`），选窗口时先按标题 `Clevo Helper` 认，其次要求尺寸至少 360×520。屏幕提示条（OSD）只有 306×78，不会被当成面板——之前只判「宽度 ≥ 300」，结果把 78px 高的提示条拿去定位，面板被推到屏幕右下角外。

真的碰上窗口在屏幕外，先看 `startup.log` 里有没有 `event loop start`：

```powershell
# 直接把窗口挪回右下角（也算一次自检：能打印 rect 说明窗口句柄找对了）
.\target\debug\clevo-app.exe --dock
```

### 排查联动是否真生效

```powershell
# 只动 Windows 侧策略（不改 EC 模式、不开窗口），直接打印结果
.\target\debug\clevo-app.exe --profile quiet
# mode=安静 target=节能 · 上限 65% · 睿频 高效型
# plan -> Some(PowerSaver) ok=true
# limits -> Some(CpuLimits { min_pct: 5, max_pct: 65 }) ok=true
# boost -> Some(CpuTuning { boost: Efficient, epp: 60 }) ok=true
```

### 排查硬件通道（都不开窗口）

```powershell
.\target\debug\clevo-app.exe --brightness 40        # 内置屏亮度：写 40% 再回读 WMI
.\target\debug\clevo-app.exe --turbo-state off      # 强冷位：读 EC、可选切换、再读回
.\target\debug\clevo-app.exe --kb-state on          # 键盘背光电源位与 EC 读回
.\target\debug\clevo-app.exe --battery              # 电池设计容量/满充/循环/历史天数
.\target\debug\clevo-app.exe --fnkeys-probe 4       # 打开 ACPI 桥监听 4 秒，打印 Fn 事件
.\target\debug\clevo-app.exe --oem-ipc "clevocc30^101^2"   # 往原厂 OutLog 写一条 IPC
.\target\debug\clevo-app.exe --resume-probe         # 睡醒对账：只读一遍，打印硬件状态与结论
.\target\debug\clevo-app.exe --resume-probe drift   # 先把硬件改成「睡醒后被重置」的样子，再对账
```

「点了自动但强冷还亮着」这类现象，用 `--turbo-state` 一次就能分清是面板状态错还是 EC 状态错。

### 排查「收进托盘后温度不动」

```powershell
# 每拍写一行：t=.. cpu=.. gpu=.. vis_rune=.. vis_win32=.. applied=.. state=..
.\target\debug\clevo-app.exe "--temp-trace=out\temp-trace.log"

# 每 12 秒自动收起/唤回一次面板，不必手动点托盘，半小时就能留下完整轨迹
$env:CLEVO_PANEL_TEST='hide-show'
.\target\debug\clevo-app.exe
```

`applied` 表示这一拍有没有把快照推给界面线程，`state` 是界面真正拿到的温度——
两者一起看就能分清是「没采样」「采样了没推」「推了但没重绘」中的哪一种。这两个开关
也进了 `is_probe_run()`，带上它们启动时不会被「交接给资源管理器」吞掉输出。

### 无头渲染（调界面时用）

debug 构建自带 rune 的 tooling，可以直接把任意页面渲染成图片或元素树，不需要开窗口：

```powershell
# 渲染概览页（--mock 走完整的模拟硬件，截图才有全部控件）
.\target\debug\clevo-app.exe --mock --scene overview --size 400x640 --snap out\overview.png
# 导出元素树，便于脚本审查布局（越界 / 文字被压扁 / key 是否齐全）
.\target\debug\clevo-app.exe --mock --scene devices --size 400x640 --tree out\tree-devices.json
```

可用场景：`overview`、`performance`、`cooling`、`lighting`、`devices`、`settings`、`dark`、`dark-overview`、`limited`、`limited-cooling`、`limited-lighting`、`limited-overview`、`mux-pending`、`dust`（`limited*` 为强制降级能力，用来验证门控；`mux-pending` / `dust` 是「待重启生效」「除尘进行中」两个中间态；不带 `--scene` 即概览页）；`--size` 必须显式写出，headless 默认按 880×620 渲染，与面板实际窗口尺寸无关。

无头渲染会关掉落盘（`AppState::disable_persistence`）：场景里带副作用的动作不会写进 `%APPDATA%\ClevoControlPanel\config.json`。

渲染完要审一遍（结构越界、文字比盒子宽、命中区太小、对比度不足、墨迹画出盒外），用 `tools/qa/` 里的脚本一条命令跑完全部 14 个场景：

```powershell
cargo build -p clevo-app
powershell -File tools\qa\run-audit.ps1     # 任何场景有问题就以 1 退出，可直接挂 CI
```

脚本分工与逐个手工跑的写法见 [`tools/qa/README.md`](tools/qa/README.md)。

---

## 项目结构

```text
.
├── Cargo.toml                  # Rust 工作区与 Release LTO 优化配置
├── crates/
│   ├── clevo-core/             # InsydeDCHU FFI、遥测解析、显示/电源/风扇/键盘/电池硬件层
│   └── clevo-app/              # Rune GPU Fluent 界面（theme / views / widgets / icons）、托盘、全局热键与后台调度
├── docs/                       # 界面预览截图
├── tools/qa/                   # 界面自检：14 场景无头渲染 + 结构/可达性/像素级审计
├── scripts/                    # 可选的本地启动/安装脚本（GBK 编码的 .cmd）
├── .github/workflows/          # GitHub Actions CI 自动构建与测试
├── .gitattributes              # launcher 脚本按二进制保存（cmd 用 cp936 读，不能被换行转换）
├── LICENSE                     # MIT License
└── README.md
```

界面代码分工：

| 文件 | 职责 |
| :--- | :--- |
| `crates/clevo-app/src/theme.rs` | Fluent 设计令牌：字体阶梯、强调色板、浅/深色表面与 sRGB→线性转换表 |
| `crates/clevo-app/src/views.rs` | 外壳（标题栏 / 导航 / 状态栏）与 6 个页面 |
| `crates/clevo-app/src/widgets.rs` | 曲线与图表：可拖点风扇曲线、温度趋势、键盘剪影 |
| `crates/clevo-app/src/icons.rs` | 24×24 描边图标库 |
| `crates/clevo-app/src/osd.rs` | 屏幕提示条：独立置顶 overlay 窗口、自动过期收起 |
| `crates/clevo-app/src/main.rs` | 启动链、节拍线程、单实例与热键守护、窗口吸附、睡醒对账入口 |
| `crates/clevo-app/src/state.rs` | 全部 UI 状态与硬件写入动作 |
| `crates/clevo-core/src/native.rs` | `InsydeDCHU` FFI：DLL 择优加载、scratch 缓冲、命令封装 |
| `crates/clevo-core/src/fnkeys.rs` | ACPI 桥 Fn 事件监听（IOCTL 注册 + 事件解码 + 断线重连） |
| `crates/clevo-core/src/oem_ipc.rs` | 原厂事件日志 `OutLog` 写入（模式／风扇／Fn 联动） |
| `crates/clevo-core/src/power.rs` | 电源方案、处理器上下限、睿频／EPP、电池报告 |
| `crates/clevo-core/src/sysinfo.rs` | WMI 只读数据：内存、磁盘、GPU、电池历史、屏幕亮度 |
| `crates/clevo-core/src/autostart.rs` | 登录计划任务（XML 生成、UTF-16LE 落盘、意图对账） |

---

## 关于项目

| 项目 | 说明 |
| :--- | :--- |
| **当前版本** | `v2.0.1`（右下角面板版） |
| **技术栈** | Rust 2024 · [Rune GPU UI](https://github.com/anomalyco/rune) · DirectX 12 / Windows 11 Fluent（Mica） |
| **作者** | **xukuncai** |
| **联系邮箱** | `xukuncai0001@gmail.com` |
| **交流 QQ 群** | **蓝天模具交流群**：`1092104015` |
| **开源协议** | [MIT License](LICENSE) |

如果这个项目对你有帮助，欢迎点一颗 **Star ⭐** 或提 **Issue / PR** 反馈更多蓝天模具机型的适配情况。

<div align="center">
  <b>蓝天模具交流群（QQ 群号：1092104015）</b><br>
  <img src="docs/qq-group.png" alt="蓝天模具交流群二维码" width="240"/>
</div>

---

## 免责声明

- OEM 的 `InsydeDCHU.dll`、`AcpiBridge` 驱动及相关固件不包含在本仓库与 Release 压缩包中，其版权归原厂所有；使用前请自行确保已安装官方驱动环境。
- 本项目与 Clevo、Insyde 及任何 OEM 厂商无官方关联；风扇、功耗与性能开关控制存在一定风险，请在自己的机型上确认兼容性后使用。