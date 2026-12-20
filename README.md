<div align="center">

<img src="rust-ui/assets/pulseuart-icon.svg" width="96" height="96" alt="PulseUART 图标">

# PulseUART

**轻快、现代、单文件便携的 Windows 串口调试与 STM32 烧录工作台**

<p>
  <a href="https://github.com/LiuLiu-QAQ/PulseUART/releases/latest"><img src="https://img.shields.io/github/v/release/LiuLiu-QAQ/PulseUART?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=0067C0&style=flat-square" alt="最新版本"></a>
  <a href="https://github.com/LiuLiu-QAQ/PulseUART/releases"><img src="https://img.shields.io/github/downloads/LiuLiu-QAQ/PulseUART/total?label=%E4%B8%8B%E8%BD%BD%E9%87%8F&color=2EA44F&style=flat-square" alt="下载量"></a>
  <img src="https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Windows%2010%2F11%20x64-0F172A?style=flat-square" alt="平台 Windows 10/11 x64">
  <img src="https://img.shields.io/badge/Rust-2024%20%C2%B7%20GPUI%20Kit-3AA0F3?style=flat-square" alt="Rust + GPUI Kit">
  <img src="https://img.shields.io/badge/%E5%8D%95%E5%85%83%E6%B5%8B%E8%AF%95-24%20passed-16A34A?style=flat-square" alt="24 passed">
</p>

<p>
  <a href="#-特性">特性</a> ·
  <a href="#-对比">对比</a> ·
  <a href="#-下载与开始">下载</a> ·
  <a href="#-系统要求">系统要求</a> ·
  <a href="#-技术手册">技术手册</a> ·
  <a href="#-从源码构建">构建</a> ·
  <a href="#-作者与致谢">作者与致谢</a>
</p>

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/01-debug-dark.png">
  <img src="docs/images/01-debug-light.png" alt="PulseUART 串口调试主界面，包含实时 RX/TX 速率卡片、带筛选工具栏的日志区域、多行发送区与串口配置面板。">
</picture>

<br>

PulseUART（原名 SerialLog Studio）使用 **Rust + GPUI Kit**（DirectX 11）原生构建，把串口日志采集、实时筛选、命令发送、STM32 系统 BootLoader（FlyMcu V0.2188 兼容）有线烧录与蓝牙/Wi-Fi 无线烧录整合进同一个无控制台黑框的便携 EXE 中。双击即用，无需安装。

## ⚡ 对比

| 维度 | PulseUART 2.0 | 传统串口助手 + 独立烧录工具 |
| --- | --- | --- |
| 分发与启动 | 单个原生 EXE（约 15 MB），无安装器、无运行库、无黑框 | 通常需要安装或携带 Python/.NET/脚本环境，需来回切换多个工具 |
| 蓝牙 SPP 稳定性 | 后台异步打开、取消与有界发送队列，断链/阻塞不卡死界面 | 同步 `WriteFile` / 阻塞读取，方向选错或断链时容易“未响应” |
| 大量日志筛选 | 包含 / 排除 / 正则实时筛选视图，磁盘 `.log` / `.bin` 始终完整 | 常见仅支持暂停滚屏或事后查找，容易漏记关键报文 |
| 烧录能力 | 统一集成 FlyMcu V0.2188（F1/F2/F4）与 WHEELTEC 有线/无线 IAP | 需要分别打开 FlyMcu、WHEELTEC 下载器和串口助手，频繁抢占 COM 口 |
| 日常开销与洁净度 | 空闲内存约 76 MB，收起态零重绘；`log/` 与 `ProgramLogs.txt` 按需创建 | 经常残留多余配置/空日志，或长期占用较高内存与 GPU 资源 |

## ✨ 特性

<table>
<tr>
<td width="50%" valign="top"><img src="docs/images/02-wired-flash.png" width="100%" alt="有线烧录页"><br><b>有线烧录（FlyMcu V0.2188 兼容）</b>：支持 STM32F1 / F2 / F4 系统 BootLoader、13 种 DTR/RTS 复位组合、HEX/BIN/S19、校验、<code>GO</code>、<code>0x73</code> 解除写保护、<code>0x82/0x92</code> 读保护与自动重同步、F1 选项字节读写、<code>FlyMcu2188Config.ini</code> 导入与 <code>ProgramLogs.txt</code> 历史；同时保留 WHEELTEC IAP 模式。</td>
<td width="50%" valign="top"><img src="docs/images/03-wireless-flash.png" width="100%" alt="无线烧录页"><br><b>无线烧录（蓝牙 SPP / Wi-Fi TCP）</b>：蓝牙直接复用 Windows 已配对的传出 COM 口，避免 RFCOMM 双连接冲突；Wi-Fi 通过可配置 TCP 端点直连，独立线程运行，支持 EOF 快速失败与耗时、重试次数、丢包率统计。</td>
</tr>
<tr>
<td colspan="2" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/05-about-dark.png"><img src="docs/images/04-about-light.png" width="100%" alt="关于页面与动态作者名片（自动适配深浅色）"></picture><br><b>关于页与动态名片</b>：居中响应式布局（最大 <code>1120px</code>），自动适配浅色 / 深色主题；内嵌主作者与协作者动态名片，首次展示后平滑收起为 <code>60px</code> 简约态，悬停按非线性缓动曲线展开，收起后零定时器唤醒与零重绘。</td>
</tr>
</table>

<table>
<tr>
<td width="50%" valign="top"><b>日志采集与实时筛选</b><br>毫秒级本地时间戳、UTF-8 / GB18030(GBK)、ANSI 去色与不可见字符转义、空闲断行（200–1000 ms）、16 字节 HEX 视图与原始 <code>.bin</code> 同步保存；筛选仅作用于预览缓存（最近 4000 条），磁盘日志完整无损。</td>
<td width="50%" valign="top"><b>发送区与高危确认</b><br>支持多行文本 / HEX 字节发送、无换行 / <code>CRLF</code> / <code>LF</code> / <code>CR</code>、10–3,600,000 ms 定时重复发送；全片擦除、读/写保护与写选项字节等高危操作均配有二次确认弹窗。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>配置无缝迁移</b><br>新配置保存于 <code>%LOCALAPPDATA%\PulseUART\settings-v2.json</code>，若尚未生成则自动回退读取旧版 <code>SerialLogStudio\settings-v2.json</code>，下次保存时完成无损迁移，不写入注册表。</td>
<td width="50%" valign="top"><b>离线优先与零冗余文件</b><br>默认完全离线运行，仅在用户主动发起 Wi-Fi 烧录时连接目标 TCP 地址；<code>log\</code> 与 <code>ProgramLogs.txt</code> 均按需懒创建，打开程序即用、不会留下空文件。</td>
</tr>
</table>

<sub>以上截图均采自最新 <code>PulseUART.exe</code> 实机界面，主图与“关于”页随 GitHub 浅色 / 深色主题自动切换。</sub>

## 📦 下载与开始

前往 **[GitHub Releases](https://github.com/LiuLiu-QAQ/PulseUART/releases/latest)** 下载最新版本的 `PulseUART.exe`（附带 `SHA256SUMS.txt` 校验文件）：

1. 双击 `PulseUART.exe` 启动，无需安装或管理员权限。
2. 连接 USB-TTL、USB CDC、ST-Link VCP 或已配对蓝牙 SPP 设备。
3. 在 **串口调试** 页选择 COM 口（默认 `115200 8N1` 无流控），点击 **打开串口** 即可开始采集。
4. 切换页面不会中断后台正在进行的串口接收或烧录任务；**清空显示** 只清空窗口预览，不影响已落盘日志。

## 💻 系统要求

- **操作系统**：Windows 10 / Windows 11（x64）
- **图形**：支持 DirectX 11 的图形设备与驱动
- **依赖**：无（静态链接单文件，无需 Python、.NET 或 WebView）

## 📚 技术手册

点击展开详细说明：

<details>
<summary><b>实时筛选规则（包含 / 排除 / 正则）</b></summary>

在 `串口调试` 顶部标题栏输入框输入条件，并在日志卡片下拉框切换匹配模式：

| 模式 | 用法 | 示例 |
| --- | --- | --- |
| 包含关键字 | 出现任意一个关键字即显示；多个用 `\|` 分隔 | `[SENSOR]`、`SENSOR\|TEMP`、`ERR\|WARN` |
| 排除关键字 | 出现任意一个关键字即隐藏；多个用 `\|` 分隔 | `DEBUG\|HEARTBEAT`、`[WIFI]` |
| 正则表达式 | 标准正则语法，适合匹配前缀、字段与组合条件 | `^\[(WARN|ERROR)\]`、`temp=\d+`、`^\[BLE\].*err` |

- 默认不区分大小写，可勾选 **区分大小写**；输入后约 250 ms 自动生效并显示 `显示 X / Y 条`。
- HEX 模式下筛选作用于“偏移 + 十六进制字节 + ASCII 预览”。

</details>

<details>
<summary><b>命令发送与定时发送</b></summary>

- **发送 / 清空发送**：发送输入框全部内容（支持多行），不会自动清空输入框。
- **追加换行**：`无`、`CRLF (\r\n)`、`LF (\n)`、`CR (\r)`（默认 `CRLF`）；留空亦可单独发送换行符。
- **字符编码**：跟随上方“编码”选项（UTF-8 / GB18030 兼容 GBK）。
- **HEX 发送**：支持 `AA BB 0C`、`AA,BB,0x0C`、`AABB0C`；非法字符或半字节会提示错误。
- **定时发送**：间隔 `10` – `3,600,000` ms，运行中修改约 300 ms 重新计时；内容为空、格式错误或串口关闭时自动停止。
- 发送字节计入底栏 `S:` 统计，不混入接收 `.log`。

</details>

<details>
<summary><b>有线烧录：STM32 系统 BootLoader（FlyMcu V0.2188）</b></summary>

面向 STM32F1 / F2 / F4 芯片自带 USART 系统存储器 BootLoader（固定 `8E1`）：

1. **固件格式**：Intel HEX、原始 BIN（默认 `0x08000000`）、Motorola S19/SREC。
2. **DTR / RTS 控制**：完整覆盖 FlyMcu 的 13 种复位与进 BootLoader 组合，默认“DTR 高电平复位，RTS 高电平进 BootLoader”；手动进 ISP 可选“不使用 RTS 和 DTR”。
3. **波特率**：默认 `115200`，支持 `600` – `460800` 常用档位。
4. **独立操作与保护恢复**：
   - **基础编程**：回读校验、编程后执行 `GO 0x08000000`、编程前自动重载固件、导入原版 `FlyMcu2188Config.ini`；
   - **选项字节**：STM32F1 选项字节读写与默认配置（`RDP=A5` + 反码 + `FF`）；
   - **保护与恢复**：读器件（版本 / PID / 容量 / 96-bit UID / 选项字节 / RDP）、全片擦除（`0x43`/`0x44`）、解除写保护（`0x73`）、启用读保护（`0x82`）、解除读保护与自动重同步（`0x92`）、读 FLASH 导出 BIN；
   - **烧录历史**：仅在实际烧录完成后追加到 `ProgramLogs.txt`（程序目录不可写时回退 `%LOCALAPPDATA%\PulseUART\`）。

已合入 **FlyMcu V0.2188**（2023-04-01）对 STM32F4 选项字节地址 `0x1FFFC000` 及读保护恢复流程的修订。未复制 RamIsp、连续换片、增量序列号、代码反拷贝、STM8/NXP/MSP430 及商业注册模块。

</details>

<details>
<summary><b>有线 / 无线烧录：WHEELTEC BootLoader 与蓝牙防卡死</b></summary>

- **WHEELTEC 有线 / 蓝牙 SPP**：仅支持 `.bin` 固件，分包可选 `2K（推荐）` / `1K` / `128 bytes`，默认波特率 `256000`。流程为 `reset` → `0xEE` → `boot` → `C` → 133 字节头 → 分包校验重试 → 两次 `EOT`。
- **Wi-Fi TCP**：默认 `192.168.4.1:1`，连接后直接发送 `boot` 握手，最多等待约 5 秒连接超时。
- **防卡死设计**：串口打开、连接取消、读写与烧录全部在独立线程执行；发送走有界 `sync_channel`（8 条或 64 KB）；读超时约 100 ms、写超时约 800 ms，避免蓝牙断链拖死界面。

> 该模式模拟 WHEELTEC BootLoader 协议，不是 ST-Link / J-Link 通用下载器，请先使用对应板型的官方 `.bin` 验证。

</details>

<details>
<summary><b>日志格式与支持设备</b></summary>

```text
# PulseUART 2.0.0
# Started: 2026-12-20T18:00:00.123+08:00
# Port: COM5 — USB-SERIAL CH340
# Serial: 115200 8N1 | Flow: None | Encoding: UTF-8 | Mode: Text
# Raw capture: COM5_20261220_180000_123.bin
# Format: [YYYY-MM-DD HH:MM:SS.mmm] message
# Idle flush: 300 ms (lines without CR/LF)
[2026-12-20 18:00:00.456] [boot] firmware v1.2.3
[2026-12-20 18:00:00.457] sensor=ok temperature=24.6
# Ended: 2026-12-20T18:05:10.789+08:00
# Received: 1234 bytes | 56 log entries
```

- 默认导出至 `<程序目录>\log`（点击 **打开串口** 时创建），文件名 `COM<n>_<YYYYMMDD>_<HHMMSS>_<ms>.log`（同毫秒自动追加 `_2`、`_3`）。
- 支持所有标准 Windows COM 口：CH340/CH343/CP2102/FT232/PL2303、STM32 USB CDC、ST-Link VCP、ESP32/ESP8266 串口及已配对经典蓝牙 SPP 虚拟串口。

</details>

<details>
<summary><b>常见问题排查</b></summary>

- **无法打开 COMx / 端口被占用**：关闭其他终端或下载器；调试与烧录不能同时占用同一端口。
- **打开串口后板子重启**：多数 STM32 开发板 DTR 电路在打开串口时触发复位，属于硬件行为。
- **蓝牙连接慢或失败**：优先选用 Windows 的 **传出（Outgoing）** COM 口并关闭蓝牙适配器省电选项。
- **中文乱码 / 断行过碎**：编码切换为 `GB18030（兼容 GBK）`；空闲断行调大至 `500 ms` 或 `1000 ms`。
- **FlyMcu 连接超时或校验失败**：确认 TX/RX 交叉连至 PA10/PA9（固定 `8E1`），尝试其他 DTR/RTS 组合或降低波特率至 `115200` / `57600`；Level 2（`RDP=0xCC`）不可解除。
- **F4 提示跳过默认选项字节**：F4 与 F1 寄存器布局不同，属于安全保护行为；普通读写与校验不受影响。

</details>

## 🔧 从源码构建

构建环境：Windows 10/11 x64、Rust `stable-x86_64-pc-windows-msvc`、Visual Studio Build Tools（勾选“使用 C++ 的桌面开发”）。

```powershell
# 发布构建 + 运行全部单元测试，产物输出至 dist\
powershell -ExecutionPolicy Bypass -File .\rust-ui\build.ps1

# 仅运行 Rust 单元测试
cargo +stable-x86_64-pc-windows-msvc test --manifest-path .\rust-ui\Cargo.toml
```

构建完成后生成 `dist\PulseUART.exe`、`dist\README.md` 与 `dist\SHA256SUMS.txt`。旧版 Win32/C++ 回退实现仍保留于 `src/` 与根目录 `build.ps1`。

<details>
<summary><b>目录结构</b></summary>

```text
PulseUART/
├── rust-ui/                Rust + GPUI Kit 当前主工程（pulse-uart）
│   ├── src/
│   │   ├── main.rs         应用状态、启动入口、事件轮询与业务动作
│   │   ├── author_cards.rs 作者名片资源、SVG 极光/波浪预处理与非线性缓动
│   │   ├── ui/             模块化界面（chrome / debug_page / flash_page / about_page / helpers）
│   │   ├── backend.rs      串口后台线程、日志解析、筛选与有界发送队列
│   │   ├── model.rs        配置持久化与旧版迁移、INI 解析、ProgramLogs 懒创建
│   │   ├── flash.rs        WHEELTEC BootLoader / IAP 协议
│   │   └── stm_isp.rs      STM32 系统 BootLoader ISP（FlyMcu V0.2188 兼容）
│   ├── assets/             V4 应用图标、头像与自适应浅/深色名片 SVG 源资源
│   └── build.ps1           Release 构建、测试与 dist 打包脚本
├── docs/images/            README 无黑边实机截图（浅色 / 深色）
├── dist/                   发布产物（PulseUART.exe、README.md、SHA256SUMS.txt）
├── src/ · tests/           旧版原生 Win32/C++ 回退实现与测试
└── tools/make_icon.py      多分辨率图标生成脚本
```

</details>

## 🔐 安全与签名说明

当前发布包为未签署 Windows Authenticode 的原生自编译 EXE：
- 不使用 UPX / 加壳、自解压、运行时释放脚本或混淆；
- manifest 为 `asInvoker`，不申请管理员权限，不安装服务、驱动或开机启动项；
- 源码全部公开可审计，可配合 `SHA256SUMS.txt` 校验发布物完整性。

如用于公司或客户环境，建议使用组织代码签名证书进行 Authenticode 签名并附加时间戳。

## 🙏 致谢

| 项目 | 用途 |
| --- | --- |
| [GPUI Kit](https://gpui-kit.com/) | 原生桌面组件、DirectX 11 渲染、曲线与转场 |
| [Argus](https://github.com/Ray-lea/Argus) | 界面视觉与文档排布参考 |
| [serialport-rs](https://github.com/serialport/serialport-rs) | 跨平台串口与 DTR/RTS 控制 |
| [chrono](https://github.com/chronotope/chrono) · [regex](https://github.com/rust-lang/regex) · [encoding_rs](https://github.com/hsivonen/encoding_rs) · [rfd](https://github.com/PolyMeilex/rfd) · [smol](https://github.com/smol-rs/smol) | 时间戳、筛选正则、编码转换、异步文件对话框与轻量异步定时 |

## 👥 作者与致谢

点击名片即可访问对应的 GitHub 主页（自动适配 GitHub 浅色 / 深色主题）：

<p align="center">
  <a href="https://github.com/LiuLiu-QAQ">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="rust-ui/assets/liuliu-qaq-dark.svg">
      <img src="rust-ui/assets/liuliu-qaq-light.svg" alt="LiuLiu-QAQ - 主作者" width="48%">
    </picture>
  </a>
  &nbsp;
  <a href="https://github.com/NoxiousKoala1">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="rust-ui/assets/noxiouskoala1-dark.svg">
      <img src="rust-ui/assets/noxiouskoala1-light.svg" alt="NoxiousKoala1 - 协作者" width="48%">
    </picture>
  </a>
</p>

- **[LiuLiu-QAQ](https://github.com/LiuLiu-QAQ)**（主作者）：项目起草 · 架构设计 · 协议集成
- **[NoxiousKoala1](https://github.com/NoxiousKoala1)**（协作者）：界面优化 · 图标设计 · 协作维护
