<div align="center">

<img src="rust-ui/assets/pulseuart-icon.svg" alt="PulseUART Icon" width="88" height="88" />

# PulseUART 2.0

**面向 Windows 的现代串口日志、调试与 STM32 烧录工作台**

使用 **Rust + GPUI Kit（DirectX 11）** 原生构建 · 单文件便携运行 · 零安装 · 无后台控制台窗口  
*原名 SerialLog Studio，支持无缝自动迁移旧版配置*

<p>
  <a href="https://github.com/LiuLiu-QAQ/PulseUART/releases/latest">
    <img src="https://img.shields.io/badge/Release-v2.0.0-0067C0?style=flat-square" alt="Release v2.0.0" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0F172A?style=flat-square" alt="Platform" />
  <img src="https://img.shields.io/badge/Rust-2024%20Edition-DEA584?style=flat-square&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/UI-GPUI%20Kit%20%2F%20DX11-3AA0F3?style=flat-square" alt="GPUI Kit" />
  <img src="https://img.shields.io/badge/STM32-F1%20%2F%20F2%20%2F%20F4-1E40AF?style=flat-square" alt="STM32" />
  <img src="https://img.shields.io/badge/Tests-24%20passed-16A34A?style=flat-square" alt="Tests" />
</p>

<p>
  <a href="#-快速开始">快速开始</a> ·
  <a href="#-界面预览">界面预览</a> ·
  <a href="#-核心特性">核心特性</a> ·
  <a href="#-使用指南">使用指南</a> ·
  <a href="#-常见问题">常见问题</a> ·
  <a href="#-从源码构建">从源码构建</a> ·
  <a href="#-作者与致谢">作者与致谢</a>
</p>

</div>

---

## 🖼 界面预览

> 视觉设计参考 [Argus](https://argustask.com/)，支持浅色 / 深色主题即时切换；内置多页面无中断后台会话。

<p align="center">
  <img src="docs/images/01-debug.png" alt="PulseUART 串口调试主界面" width="96%" />
</p>

| 有线烧录（FlyMcu V0.2188 全功能兼容） | 无线烧录（蓝牙 SPP / Wi-Fi TCP） |
| :---: | :---: |
| <img src="docs/images/02-wired-flash.png" alt="有线烧录页" width="100%" /> | <img src="docs/images/03-wireless-flash.png" alt="无线烧录页" width="100%" /> |

| 关于与作者名片（浅色模式） | 关于与作者名片（深色模式） |
| :---: | :---: |
| <img src="docs/images/04-about.png" alt="关于页浅色模式" width="100%" /> | <img src="docs/images/05-about-dark.png" alt="关于页深色模式" width="100%" /> |

---

## ✨ 核心特性

| 模块 | 能力亮点 |
| --- | --- |
| **📡 串口调试** | 自动枚举 COM 口并展示驱动名称（如 `COM5 — USB-SERIAL CH340`）；支持 5/6/7/8 数据位、None/Odd/Even 校验、1/2 停止位、RTS/CTS 与 XON/XOFF 流控；实时 RX/TX 速率与 GPU 波形图 |
| **🧾 日志与筛选** | 毫秒级本地时间戳、UTF-8 / GB18030(GBK)、ANSI 去色与不可见字符转义、空闲断行（200–1000 ms）、16 字节 HEX 视图、同步保存原始 `.bin`；支持包含 / 排除 / 正则 / 区分大小写实时筛选（磁盘日志始终完整） |
| **⌨️ 数据发送** | 多行文本 / HEX 发送、可选无换行 / `CRLF` / `LF` / `CR`、定时循环发送（10–3,600,000 ms）、有界队列异步发送防界面阻塞 |
| **⚡ 有线烧录** | 默认兼容 **FlyMcu V0.2188**（STM32F1/F2/F4 系统 BootLoader）：13 种 DTR/RTS 复位组合、HEX/BIN/S19、校验、`GO`、`0x73` 解除写保护、`0x82/0x92` 读保护与自动重同步、F1 选项字节读写、`FlyMcu2188Config.ini` 导入、`ProgramLogs.txt` 按需记录、读 FLASH；同时保留 **WHEELTEC IAP** 模式 |
| **📶 无线烧录** | 复用 Windows 已配对经典蓝牙 SPP COM 口（避免双连接冲突），或通过可配置 **Wi-Fi TCP** 地址端口直连；独立线程运行，EOF 快速失败，展示耗时、重试次数与丢包率 |
| **🎨 极致轻量体验** | 单个原生 EXE（约 15 MB），无控制台黑框，空闲内存约 76 MB；内置动态作者名片（首次展示后自动收起为简约卡片，悬停按非线性缓动展开，空闲零重绘）；`ProgramLogs.txt` 与 `log/` 均按需懒创建，启动零多余文件 |

---

## 🚀 快速开始

1. 前往 **[Releases](https://github.com/LiuLiu-QAQ/PulseUART/releases/latest)** 下载 `PulseUART.exe`（可对照 `SHA256SUMS.txt` 校验完整性）。
2. 双击直接运行——无需安装、无需管理员权限、不依赖 Python / .NET / WebView。
3. 给开发板上电并连接 USB-TTL、USB CDC、ST-Link VCP 或已配对蓝牙串口。
4. 在顶部导航选择 **串口调试**，选中 COM 口（默认为 `115200 8N1` 无流控），点击 **打开串口** 即可实时采集并保存日志。
5. 切换至 **有线烧录** / **无线烧录** / **关于** 页面不会中断后台正在进行的串口接收或烧录任务。

> **提示**：**清空显示** 只清空窗口中的最近 4000 条实时预览，不会删除已经写入磁盘的 `.log` 或 `.bin` 文件。

---

## 📖 使用指南

<details>
<summary><b>1. 实时筛选（只看某一类报文）</b></summary>

在 `串口调试` 页面顶部标题栏输入框中可以边采集边筛选，也可以对窗口缓存重新筛选；日志卡片中的下拉框用于切换匹配模式：

| 模式 | 用法 | 示例 |
| --- | --- | --- |
| 包含关键字 | 出现任意一个关键字就显示；多个关键字用 `\|` 分隔 | `[SENSOR]`、`SENSOR\|TEMP`、`ERR\|WARN` |
| 排除关键字 | 出现任意一个关键字就隐藏；多个关键字用 `\|` 分隔 | `DEBUG\|HEARTBEAT`、`[WIFI]` |
| 正则表达式 | 标准正则语法，适合按开头标签、字段和复杂组合筛选 | `^\[(WARN|ERROR)\]`、`temp=\d+`、`^\[BLE\].*err` |

- 默认不区分大小写，可勾选 **区分大小写**；输入后约 250 ms 自动生效，并显示 `显示 X / Y 条`。
- 筛选**仅影响界面显示**，`.log` 和 `.bin` 始终记录全部原始数据。
- 窗口缓存保留最近 4000 条；HEX 模式下筛选针对“偏移 + 十六进制字节 + ASCII 预览”。

</details>

<details>
<summary><b>2. 发送命令与定时发送</b></summary>

窗口底部的 **发送区** 在串口打开后启用：

- **发送 / 清空发送**：发送输入框全部内容（支持多行），不会自动清空输入框。
- **追加换行**：可选 `无`、`CRLF (\r\n)`、`LF (\n)`、`CR (\r)`，默认 `CRLF`。留空也可单独发送换行符。
- **字符编码**：跟随上方“编码”选项（UTF-8 / GB18030 兼容 GBK）。
- **HEX 发送**：支持 `AA BB 0C`、`AA,BB,0x0C`、`AABB0C` 等格式，非法字符或半字节会立即提示。
- **定时发送**：间隔范围 `10` – `3,600,000` ms；运行中修改间隔约 300 ms 自动重新计时。内容为空、HEX 非法或串口关闭时自动停止。
- 发送内容计入底栏 `S:` 统计，但不会混入接收日志 `.log`。

</details>

<details>
<summary><b>3. 有线烧录：STM32 系统 BootLoader（FlyMcu V0.2188 兼容）</b></summary>

面向 STM32F1 / F2 / F4 芯片自带 USART 系统存储器 BootLoader（固定 `8E1`），不要求开发板预先烧有 WHEELTEC APP。

1. **选择固件**：支持 Intel HEX、原始 BIN（默认 `0x08000000`）、Motorola S19/SREC。
2. **DTR / RTS 控制方式**：完整覆盖原版 FlyMcu 的 13 种复位与进 BootLoader 组合，默认“DTR 高电平复位，RTS 高电平进 BootLoader”；手动进 ISP 可选“不使用 RTS 和 DTR”。
3. **选择 COM 口与波特率**：默认 `115200`，支持 `600` 至 `460800` 全部常用档位。
4. **常用功能**：
   - **基础编程**：校验、编程后执行 `GO 0x08000000`、编程前自动重载固件、导入原版 `FlyMcu2188Config.ini`；
   - **选项字节**：支持 STM32F1 选项字节读写与默认配置（`RDP=A5` + 反码 + `FF`）；
   - **保护与恢复**：读器件（版本/PID/容量/96-bit UID/选项字节/RDP）、全片擦除（`0x43`/`0x44`）、解除写保护（`0x73`）、启用读保护（`0x82`）、解除读保护与自动重同步（`0x92`）、读 FLASH 导出 BIN（高危操作均有二次确认提示）；
   - **烧录历史**：按需记录到 `ProgramLogs.txt`（仅在实际烧录完成后才会创建文件，若程序目录不可写则回退至 `%LOCALAPPDATA%\PulseUART\`）。

协议严格按 ST AN3155 实现，并已合入 **FlyMcu V0.2188**（2023-04-01）对 F4 选项字节地址 `0x1FFFC000` 及读保护恢复流程的修订。

> **范围说明**：本工具聚焦 STM32 串口 ISP 核心流程；未包含原版 RamIsp、连续换片、增量序列号、代码反拷贝、STM8/NXP/MSP430 及商业注册模块。F4 选项字节布局与 F1 不同，普通编程/校验/运行不受影响，但自动写入 F1 默认选项字节会被安全跳过。

</details>

<details>
<summary><b>4. 有线烧录：WHEELTEC BootLoader / STM32 IAP</b></summary>

将 `烧录协议` 切换为 `WHEELTEC BootLoader / IAP` 即可使用原流程：

1. 仅支持 `.bin` 固件。
2. 分包大小可选 `2K（推荐）` / `1K` / `128 bytes`，默认波特率 `256000`。
3. 自动发送 `reset` → 等待 `0xEE` → 发送 `boot` → 等待 `C` → 写入 133 字节固件头 → 分包传输与 `ACK/NAK/0xAA` 重试 → 两次 `EOT` 结束。

`0x55` / `0x66` / `0x77` / `0x88` / `0x99` / `0xAA` 等异常响应均已映射为清晰的中文提示。

</details>

<details>
<summary><b>5. 无线烧录（蓝牙 SPP 与 Wi-Fi TCP）</b></summary>

- **经典蓝牙 SPP**：在 Windows“蓝牙和其他设备 → 更多蓝牙设置 → COM 端口”确认存在传出（Outgoing）COM 口，直接在程序中选择该 COM 口（默认 `256000`），避免 RFCOMM 双连接冲突。
- **Wi-Fi TCP**：连接到模块热点后填写地址与端口（默认 `192.168.4.1:1`），直接发送 `boot` 握手。网络操作全部在后台线程执行，EOF 或超时快速失败不阻塞界面。

> 该模式模拟 WHEELTEC BootLoader 协议，不是 ST-Link / J-Link 通用下载器；请先使用对应板型的官方 `.bin` 固件验证。

</details>

<details>
<summary><b>6. 蓝牙与防卡死设计</b></summary>

- 串口打开、连接取消、读取与写入全部与 UI 线程彻底隔离，按 session ID 丢弃过期回调；
- 发送采用有界 `sync_channel`（上限 8 条或 64 KB），阻塞时友好提示“发送队列已满”；
- 读超时约 100 ms、写超时约 800 ms，关闭串口或蓝牙断链不会无限卡死；
- 调试与烧录不能同时占用同一个 COM 口，切换前请先关闭原会话。

</details>

<details>
<summary><b>7. 日志格式与配置路径</b></summary>

文本模式 `.log`（UTF-8 with BOM，换行统一为 CRLF）：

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

HEX 模式示例：

```text
[2026-12-20 18:00:00.456] 00000000  7B 22 74 65 6D 70 22 3A 32 34 2E 36 7D 0A 00 FF  |{"temp":24.6}...|
```

- 默认导出目录：`<程序目录>\log`（仅在点击 **打开串口** 时自动创建），文件命名 `COM<n>_<YYYYMMDD>_<HHMMSS>_<ms>.log`（同毫秒自动追加 `_2`、`_3` 防覆盖）。
- 配置文件：`%LOCALAPPDATA%\PulseUART\settings-v2.json`（若不存在会自动回退读取旧版 `%LOCALAPPDATA%\SerialLogStudio\settings-v2.json`，下次保存时无损迁移；不写入注册表）。

</details>

<details>
<summary><b>8. 支持的串口设备</b></summary>

只要 Windows 识别为标准 COM 口即可直接使用：

- CH340 / CH343 / CP2102 / FT232 / PL2303 等 USB-TTL；
- STM32 USB CDC、ST-Link / STM32CubeProgrammer 虚拟串口；
- ESP32 / ESP8266 调试串口；
- 已配对的经典蓝牙 SPP 虚拟串口；
- 传统主板串口、扩展坞串口及调试器串口通道。

</details>

---

## ❓ 常见问题

<details>
<summary><b>提示“无法打开 COMx”或“端口被占用”</b></summary>
关闭其他正在占用该串口的终端、下载器或串口助手；部分调试器会独占端口，请先断开其串口连接。
</details>

<details>
<summary><b>打开串口后板子重启了</b></summary>
许多 STM32 开发板的 USB 串口 DTR 电路会在打开端口时触发复位，这是硬件电路行为，重启日志会被完整记录。
</details>

<details>
<summary><b>蓝牙串口打开很慢或失败 / 中文乱码 / 一行数据被拆开</b></summary>

- **蓝牙连接**：优先选择 Windows 创建的 **传出（Outgoing）** COM 口，并关闭蓝牙适配器省电选项。
- **中文乱码**：将“编码”切换为 `GB18030（兼容 GBK）` 后重新打开串口。
- **断行过碎**：将“空闲断行”调大至 `500 ms` 或 `1000 ms`。
- **`\x00` / `\x1B` 文本**：不可见控制字符会被安全转义；需要原始字节分析请使用 `.bin` 或 HEX 模式。

</details>

<details>
<summary><b>FlyMcu 兼容模式连接超时 / 校验失败 / F4 跳过选项字节</b></summary>

- 确认 TX/RX 交叉连接至 PA10/PA9（USART1）、供电稳定（固定 `8E1`）；如自动下载电路反相，可尝试其他 DTR/RTS 组合或手动拉高 BOOT0 复位后选“不使用 RTS 和 DTR”。
- 写入或校验失败时先检查固件地址（`0x08000000` 起始）、RDP/WRP 保护状态，线长或波特率不稳定可降回 `115200` / `57600`。Level 2（`RDP=0xCC`）不可解除。
- F4 选项字节布局与 F1 不同，跳过自动写 F1 默认选项字节属于安全保护行为。

</details>

<details>
<summary><b>WHEELTEC / Wi-Fi 烧录握手失败或超时</b></summary>

确认固件与开发板 BootLoader 匹配且端口未被占用。Wi-Fi 模式最多等待约 5 秒连接超时；超时后界面会自动恢复可操作状态并给出原因。

</details>

---

## 🛠 从源码构建

### Rust + GPUI Kit（当前发布版）

环境要求：Windows 10/11 x64、Rust `stable-x86_64-pc-windows-msvc`、Visual Studio Build Tools（“使用 C++ 的桌面开发”）。

```powershell
powershell -ExecutionPolicy Bypass -File .\rust-ui\build.ps1
```

脚本会在 MSVC 环境下执行 Release 构建（静态链接、LTO、strip）与全部单元测试，并输出：

- `dist\PulseUART.exe`
- `dist\README.md`
- `dist\SHA256SUMS.txt`

仅运行单元测试：

```powershell
cargo +stable-x86_64-pc-windows-msvc test --manifest-path .\rust-ui\Cargo.toml
```

### 旧版原生 Win32/C++（保留作回退）

```powershell
powershell -ExecutionPolicy Bypass -File .\build.ps1 -Clean
```

---

## 🛡 安全与降低杀软误报说明

- 纯原生 Rust + GPUI Kit（DirectX 11）单文件构建，**无** UPX/加壳、自解压、脚本加载或代码混淆；
- manifest 为 `asInvoker`，不申请管理员权限，不安装服务/驱动/计划任务/开机自启；
- 默认完全离线本地运行；仅在用户主动点击 **开始 Wi-Fi 烧录** 时连接用户填写的 TCP 地址；
- 嵌入标准 PE 版本信息与图标，源码全部公开可审计。

> 任何未签名的自编译 EXE 都无法保证在所有杀毒引擎下零误报；如用于企业或客户分发，建议使用组织的代码签名证书进行 Authenticode 签名并添加时间戳。

---

## 📂 目录结构

```text
PulseUART/
├── rust-ui/                Rust + GPUI Kit 当前主工程（pulse-uart）
│   ├── src/
│   │   ├── main.rs         应用状态、启动入口、事件轮询与业务动作
│   │   ├── author_cards.rs 作者名片资源、SVG 极光/波浪预处理与非线性缓动
│   │   ├── ui/             模块化界面（chrome / debug_page / flash_page / about_page / helpers）
│   │   ├── backend.rs      串口后台线程、日志解析、筛选与收发队列
│   │   ├── model.rs        配置持久化（含旧版迁移）、INI 解析与 ProgramLogs 懒创建
│   │   ├── flash.rs        WHEELTEC BootLoader / IAP 协议
│   │   └── stm_isp.rs      STM32 系统 BootLoader ISP（FlyMcu V0.2188 兼容）
│   ├── assets/             V4 应用图标、头像与自适应浅/深色名片 SVG 源资源
│   └── build.ps1           Release 构建、测试与 dist 打包脚本
├── docs/images/            README 实机界面截图
├── dist/                   发布产物（PulseUART.exe、README.md、SHA256SUMS.txt）
├── src/                    旧版原生 Win32/C++ 回退实现
├── tests/                  旧版 C++ 核心单元测试
├── resources/              旧版资源与 manifest
└── tools/make_icon.py      多分辨率图标生成脚本
```

---

## 👥 作者与致谢

点击名片即可访问对应的 GitHub 主页（自动适配 GitHub 浅色 / 深色主题）：

<p align="center">
  <a href="https://github.com/LiuLiu-QAQ">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="rust-ui/assets/liuliu-qaq-dark.svg" />
      <img src="rust-ui/assets/liuliu-qaq-light.svg" alt="LiuLiu-QAQ - 主作者" width="48%" />
    </picture>
  </a>
  &nbsp;
  <a href="https://github.com/NoxiousKoala1">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="rust-ui/assets/noxiouskoala1-dark.svg" />
      <img src="rust-ui/assets/noxiouskoala1-light.svg" alt="NoxiousKoala1 - 协作者" width="48%" />
    </picture>
  </a>
</p>

- **[LiuLiu-QAQ](https://github.com/LiuLiu-QAQ)**（主作者）：项目起草 · 架构设计 · 协议集成
- **[NoxiousKoala1](https://github.com/NoxiousKoala1)**（协作者）：界面优化 · 图标设计 · 协作维护
- 界面视觉参考 **[Argus](https://argustask.com/)**；底层采用 **Rust** 与 **GPUI Kit**。
