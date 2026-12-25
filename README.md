<div align="center">

<img src="rust-ui/assets/pulseuart-icon.svg" width="88" height="88" alt="PulseUART">

# PulseUART

**轻快、现代、单文件便携的 Windows 串口调试与 STM32 烧录工具**

<p>
  <a href="https://github.com/LiuLiu-QAQ/PulseUART/releases/latest"><img src="https://img.shields.io/github/v/release/LiuLiu-QAQ/PulseUART?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=2f80ed" alt="最新版本"></a>
  <a href="https://github.com/LiuLiu-QAQ/PulseUART/actions/workflows/ci.yml"><img src="https://github.com/LiuLiu-QAQ/PulseUART/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/%E6%94%AF%E6%8C%81-STM32%20F1%20%C2%B7%20F2%20%C2%B7%20F4-2ea44f" alt="支持 STM32 F1 / F2 / F4">
  <img src="https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Windows%2010%20%2F%2011%20(x64)-0078D4" alt="平台 Windows 10 / 11 (x64)">
  <img src="https://img.shields.io/badge/%E6%9E%84%E5%BB%BA-Rust%20%C2%B7%20GPUI%20Kit-B7410E?logo=rust&logoColor=white" alt="构建 Rust · GPUI Kit">
  <a href="LICENSE"><img src="https://img.shields.io/badge/%E8%AE%B8%E5%8F%AF%E8%AF%81-GPL--3.0-A42E2B?logo=gnu&logoColor=white" alt="许可证 GPL-3.0"></a>
</p>

<p>
  <a href="#快速开始">快速开始</a> ·
  <a href="#核心功能">核心功能</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="#从源码构建">构建</a> ·
  <a href="#作者与致谢">作者</a>
</p>

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/preview-debug-dark.png">
  <img src="docs/images/preview-debug-light.png" alt="PulseUART 串口调试主界面" width="100%">
</picture>

PulseUART 使用 **Rust + GPUI Kit（DirectX 11）** 原生构建，将串口日志采集、实时筛选、命令发送、STM32 系统 BootLoader（ST AN3155 USART ISP）有线烧录与蓝牙 SPP 无线烧录（标准 YMODEM / XMODEM 与 AN3155）整合进单个无控制台黑框的便携 EXE 中。

---

## 快速开始

1. 前往 **[GitHub Releases](https://github.com/LiuLiu-QAQ/PulseUART/releases/latest)** 下载 `PulseUART.exe`（可对照 `SHA256SUMS.txt` 校验）。
2. 双击直接运行——**无需安装**、无需管理员权限、不依赖 Python / .NET / WebView。
3. 连接 USB-TTL、USB CDC、ST-Link VCP 或已配对的蓝牙 SPP 串口，在「串口调试」选择 COM 口并点击 **打开串口**（默认 `115200 8N1`）。

> **系统要求**：Windows 10 / 11（x64），支持 DirectX 11 的显卡与驱动。  
> **洁净设计**：`log\` 目录与 `ProgramLogs.txt` 均按需创建，启动软件不会产生多余空文件。

> [!WARNING]
> **实机测试说明**：当前版本已完成软件构建、单元测试与桌面界面验证，部分烧录链路（如 STM32 F1 / F2 / F4 读/写保护与选项字节操作、经典蓝牙 SPP 无线烧录）与部分 USB 转串口硬件尚未完成全面实机端到端测试。执行擦除、选项字节写入或保护切换等敏感操作前，请结合目标开发板与 BootLoader 实际情况备份并谨慎验证；欢迎通过 [Issues](https://github.com/LiuLiu-QAQ/PulseUART/issues) 反馈实测结果。

---

## 核心功能

| 模块 | 主要能力 |
| --- | --- |
| **串口调试** | 自动枚举 COM 口并显示设备名；支持 5/6/7/8 数据位、None/Odd/Even 校验、1/2 停止位、RTS/CTS 与 XON/XOFF 流控；任务管理器风格 RX/TX 速率网格图、可拖拽分栏、快捷指令收藏与 TXT/CSV 导出 |
| **日志与筛选** | 毫秒级时间戳、UTF-8 / GB18030(GBK)、ANSI 去色与控制符转义、空闲断行、16 字节 HEX、同步保存 `.bin`；支持包含 / 排除 / 正则实时筛选，磁盘日志始终完整 |
| **有线烧录** | 默认基于公开 **ST AN3155** 规范（STM32F1 / F2 / F4 系统 BootLoader）：13 种 DTR/RTS 复位组合、HEX/BIN/S19、校验、`GO`、`0x73` 解除写保护、`0x82/0x92` 读保护与自动重同步、F1 选项字节读写、读 FLASH；同时支持标准 **YMODEM / XMODEM-1K / XMODEM-CRC** 串口传输 |
| **无线烧录** | 聚焦经典蓝牙 SPP（复用 Windows 已配对传出 COM 口，避免双连接冲突）：支持标准 **YMODEM / XMODEM（8N1 通用）** 与 **ST AN3155（需模块支持 8E1）**；异步线程隔离，显示耗时、重试与丢包率 |
| **轻量体验** | 单文件约 15 MB、空闲内存约 20–22 MB（私有工作集）、无控制台黑框；所有选项与布局自动持久化到本地；高危烧录操作二次确认 |

---

## 界面预览

### 有线烧录（STM32 系统 BootLoader · AN3155）
支持基础编程、选项字节、保护与恢复及烧录历史四个子标签。

<img src="docs/images/preview-wired-flash.png" alt="PulseUART 有线烧录界面" width="100%">

### 无线烧录（蓝牙 SPP · YMODEM / XMODEM / AN3155）
复用 Windows 已配对的传出 COM 口，后台独立线程执行，传输过程中可自由切换页面或停止烧录。

<img src="docs/images/preview-wireless-flash.png" alt="PulseUART 无线烧录界面" width="100%">

### 设置（外观与性能 / 日志 / 安全）
集中管理深色主题、精简动效开关、日志缓存上限、时间戳格式、速率网格与高危烧录二次确认；更改自动持久化到本地。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/preview-settings-dark.png">
  <img src="docs/images/preview-settings-light.png" alt="PulseUART 设置界面" width="100%">
</picture>

<details>
<summary><b>深色模式预览</b></summary>

<p>串口调试主界面（深色）：</p>
<img src="docs/images/preview-debug-dark.png" alt="PulseUART 串口调试主界面（深色模式）" width="100%">

<p>设置界面（深色）：</p>
<img src="docs/images/preview-settings-dark.png" alt="PulseUART 设置界面（深色模式）" width="100%">

</details>

---

## 技术手册

<details>
<summary><b>实时筛选规则（包含 / 排除 / 正则）</b></summary>

在 `串口调试` 顶部输入框输入条件，在日志卡片下拉框切换模式：

| 模式 | 用法 | 示例 |
| --- | --- | --- |
| 包含关键字 | 出现任意关键字即显示，多个用 `\|` 分隔 | `[SENSOR]`、`SENSOR\|TEMP`、`ERR\|WARN` |
| 排除关键字 | 出现任意关键字即隐藏，多个用 `\|` 分隔 | `DEBUG\|HEARTBEAT`、`[WIFI]` |
| 正则表达式 | 标准正则语法 | `^\[(WARN|ERROR)\]`、`temp=\d+` |

- 默认不区分大小写，可勾选 **区分大小写**；输入后约 250 ms 自动生效。
- 窗口默认缓存最近 4000 条预览（可在「设置」中切换 `2000` / `4000` / `10000` / `20000`）；`.log` 与 `.bin` 磁盘文件始终完整。

</details>

<details>
<summary><b>命令发送与定时发送</b></summary>

- 支持多行文本与 HEX 字节发送（`AA BB 0C`、`AA,BB,0x0C`、`AABB0C`）。
- 追加换行可选 `无`、`CRLF (\r\n)`、`LF (\n)`、`CR (\r)`（默认 `CRLF`）。
- 字符编码跟随上方“编码”设置（UTF-8 / GB18030 兼容 GBK）。
- 定时发送间隔范围 `10` – `3,600,000` ms，发送字节不混入接收日志 `.log`。

</details>

<details>
<summary><b>有线烧录：STM32 系统 BootLoader（ST AN3155）</b></summary>

- 面向 STM32F1 / F2 / F4 芯片自带 USART 系统存储器 BootLoader（固定 `8E1`），支持 Intel HEX、BIN（默认 `0x08000000`）、S19/SREC。
- 提供 13 种常见 DTR/RTS 复位与进 BootLoader 电路组合，以及 `600` – `460800` 常用波特率。
- 支持 STM32F4 选项字节地址 `0x1FFFC000` 与读保护恢复重同步；读器件、全片擦除（`0x43`/`0x44`）、解除写保护（`0x73`）、读保护/恢复（`0x82`/`0x92`）、读 FLASH 与 F1 选项字节均已集成；所有选项自动持久化，启动即恢复上次设置。
- **范围说明**：未包含 RamIsp、连续换片、增量序列号、代码反拷贝、STM8/NXP/MSP430 及商业注册模块；F4 跳过自动写入 F1 默认选项字节属于安全保护。

</details>

<details>
<summary><b>标准 YMODEM / XMODEM 与蓝牙防卡死</b></summary>

- **标准 YMODEM / XMODEM-1K / XMODEM-CRC（有线 / 蓝牙 SPP）**：纯公开 Chuck Forsberg 帧规范（`SOH`/`STX`/`EOT`/`ACK`/`NAK`/`CAN`/`CRC-16/XMODEM`/`0x1A` 填充），使用 `8N1`，兼容大多数蓝牙 SPP 透传模块与开源 BootLoader；默认波特率 `115200`。
- **蓝牙 SPP · ST AN3155 模式**：复用 STM32 系统 BootLoader 协议直连已配对传出 COM 口，需蓝牙透传模块支持 `8E1` 奇偶校验且目标芯片已进入系统 BootLoader。
- **防卡死设计**：打开串口、连接取消、读写与烧录全部独立线程执行；发送走有界 `sync_channel`（8 条或 64 KB）；读超时约 100 ms、写超时约 800 ms；中止传输时主动发送 `CAN`。

</details>

<details>
<summary><b>日志格式、配置路径与支持设备</b></summary>

```text
# PulseUART 2.3.0
# Started: 2026-12-20T18:00:00.123+08:00
# Port: COM5 — USB-SERIAL CH340
# Serial: 115200 8N1 | Flow: None | Encoding: UTF-8 | Mode: Text
[2026-12-20 18:00:00.456] [boot] firmware v1.2.3
```

- 默认导出至 `<程序目录>\log`（点击 **打开串口** 时创建），文件命名 `COM<n>_<YYYYMMDD>_<HHMMSS>_<ms>.log`。
- 配置文件：`%LOCALAPPDATA%\PulseUART\settings-v2.json`。
- 支持 CH340/CH343/CP2102/FT232/PL2303、STM32 USB CDC、ST-Link VCP、ESP32/ESP8266 串口及已配对经典蓝牙 SPP 虚拟串口。

</details>

<details>
<summary><b>常见问题排查</b></summary>

- **端口被占用**：关闭其他终端或下载器；调试与烧录不能同时占用同一 COM 口。
- **打开串口后板子重启**：多数 STM32 开发板 DTR 电路在打开串口时触发复位，属硬件行为。
- **蓝牙打开慢或失败**：优先选用 Windows 的 **传出（Outgoing）** COM 口并关闭适配器省电。
- **中文乱码 / 断行过碎**：编码切至 `GB18030`，空闲断行调大至 `500 ms` 或 `1000 ms`。
- **STM32 ISP 连接超时或校验失败**：确认 TX/RX 交叉接 PA10/PA9（`8E1`），尝试其他 DTR/RTS 组合或降回 `115200` / `57600`；Level 2（`RDP=0xCC`）不可解除。

</details>

---

## 从源码构建

需要 Windows 10/11 x64、Rust `stable-x86_64-pc-windows-msvc` 与 Visual Studio Build Tools（“使用 C++ 的桌面开发”）：

```powershell
# Release 构建 + 运行全部单元测试（产物输出至 dist\）
powershell -ExecutionPolicy Bypass -File .\rust-ui\build.ps1

# 仅运行 Rust 单元测试
cargo +stable-x86_64-pc-windows-msvc test --manifest-path .\rust-ui\Cargo.toml
```

<details>
<summary><b>目录结构</b></summary>

```text
PulseUART/
├── rust-ui/                Rust + GPUI Kit 当前主工程（pulse-uart）
│   ├── src/
│   │   ├── main.rs         应用状态、入口、事件轮询与业务动作
│   │   ├── author_cards.rs 作者名片资源、SVG 预处理与非线性缓动
│   │   ├── ui/             模块化界面（chrome / debug_page / flash_page / settings_page / about_page / helpers）
│   │   ├── backend.rs      串口线程、日志解析、筛选与有界队列
│   │   ├── model.rs        配置持久化、旧版迁移与 ProgramLogs 懒创建
│   │   ├── flash.rs        标准 YMODEM / XMODEM-1K / XMODEM-CRC 串口传输
│   │   └── stm_isp.rs      STM32 系统 BootLoader ISP（ST AN3155）
│   ├── assets/             V4 应用图标、头像与自适应浅/深色名片 SVG
│   └── build.ps1           Release 构建、测试与 dist 打包脚本
├── .github/workflows/      CI 测试与自动构建发布（含 Artifact Attestation）
├── docs/images/            README 无黑边实机截图
├── dist/                   发布产物（README.md、LICENSE、THIRD-PARTY-NOTICES.md、SHA256SUMS.txt）
├── LICENSE                 GNU GPL-3.0 协议文本
├── SECURITY.md             安全政策与发布物校验说明
└── THIRD-PARTY-NOTICES.md  第三方依赖许可声明
```

</details>

---

## 作者与致谢

点击名片访问 GitHub 主页：

<p align="center"><a href="https://github.com/LiuLiu-QAQ"><picture><source media="(prefers-color-scheme: dark)" srcset="rust-ui/assets/liuliu-qaq-dark.svg"><img src="rust-ui/assets/liuliu-qaq-light.svg" alt="LiuLiu-QAQ - 主作者" width="49%"></picture></a> <a href="https://github.com/NoxiousKoala1"><picture><source media="(prefers-color-scheme: dark)" srcset="rust-ui/assets/noxiouskoala1-dark.svg"><img src="rust-ui/assets/noxiouskoala1-light.svg" alt="NoxiousKoala1 - 协作者" width="49%"></picture></a></p>

- **[LiuLiu-QAQ](https://github.com/LiuLiu-QAQ)**（主作者）：项目起草 · 架构设计 · 协议集成
- **[NoxiousKoala1](https://github.com/NoxiousKoala1)**（协作者）：界面优化 · 图标设计 · 协作维护
- 界面视觉灵感参考 **[Argus](https://github.com/Ray-lea/Argus)**（未复用其源码或素材）；基于 **Rust**、[GPUI Kit](https://gpui-kit.com/)、[serialport-rs](https://github.com/serialport/serialport-rs) 等开源项目构建，完整依赖许可详见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。
- 感谢 linuxdo[https://linux.do/] 社区的各位佬友的支持。
- **开源协议**：本项目源代码采用 [GNU GPL-3.0](LICENSE) 协议开源。作者头像图片保留各自原作者权利，不纳入代码 GPL-3.0 授权范围。
- **免责声明**：PulseUART 为独立开源互操作工具，与 STMicroelectronics 无官方关联；相关名称与商标归各自权利人所有。
- **校验与安全**：Release 产物由 GitHub Actions 从公开源码自动构建（manifest 为 `asInvoker`，默认离线运行，暂未接入商业代码签名证书）；下载后可通过 `SHA256SUMS.txt` 或 `gh attestation verify PulseUART.exe --owner LiuLiu-QAQ` 校验来源与完整性，详见 [SECURITY.md](SECURITY.md)。
