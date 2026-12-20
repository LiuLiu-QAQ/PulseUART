# PulseUART 2.0 交接文档

本文档面向后续接手开发、排障和发版的人，记录需求演进、代码结构、协议逆向结论、已修问题、验证边界和后续注意事项。

## 1. 项目目标与最终形态

PulseUART（原名 SerialLog Studio）是一个 Windows 桌面串口日志、调试与 STM32 烧录工具，面向 USB-TTL、UART、USB CDC、ST-Link VCP、经典蓝牙 SPP、WHEELTEC 无线模块和 STM32 系统 BootLoader。

最终当前版本是 Rust + GPUI Kit 的四个页面：

1. `串口调试`
2. `有线烧录`
3. `无线烧录`
4. `关于`

当前发布物为单个原生 EXE：

```text
dist\PulseUART.exe
```

不需要安装器。根目录还保留旧的原生 Win32/C++ 实现作为历史回退，但当前开发、构建和验证都应以 `rust-ui/` 为准。

### 当前最终构建快照

- 版本资源：`2.0.0`（`SUBSYSTEM:WINDOWS`，无控制台窗口）
- Release 大小：`15,550,464` 字节
- SHA-256：`8FA6FE2D1799A99F3834C9CF4194420307298D63369D7675C6C2E31B88F8783E`
- 单元测试：24 项全部通过（含配置自动迁移、`ProgramLogs.txt` 按需懒创建、作者名片 SVG 预处理及非线性缓动曲线校验）
- 配置路径：`%LOCALAPPDATA%\PulseUART\settings-v2.json`（兼容自动回退读取旧版 `SerialLogStudio\settings-v2.json`）

如果后续修改代码并重新构建，应以新的 `dist\SHA256SUMS.txt` 为准。

## 2. 需求演进

### 2.1 串口日志与 AI 分析

最初需求是打开任意一个 COM 口，接收另一侧日志或数据，并导出到目录：

- 默认导出到程序同目录的 `log` 文件夹；
- 按时间生成日志文件名；
- 每行附本地时间戳和换行，便于直接交给 AI 分析；
- 支持 USB-TTL、蓝牙 SPP COM、调试串口等标准 Windows COM 口。

### 2.2 大量报文筛选

增加显示筛选，不删除磁盘原始日志：

- 包含关键字；
- 排除关键字；
- 正则表达式；
- 区分大小写；
- 筛选只影响窗口显示，`.log` 和 `.bin` 始终完整。

### 2.3 发送区

发送区支持：

- 多行文本；
- 文本 / HEX；
- 无换行 / CRLF / LF / CR；
- 定时发送和间隔；
- 清空发送框；
- 有界发送队列，避免写阻塞卡住 UI。

### 2.4 经典蓝牙 SPP 与两个 COM 口

Windows 对已配对 SPP 设备可能显示两个 COM 口：

- 传出 / Outgoing：电脑主动连接模块时使用；
- 传入 / Incoming：模块主动回连电脑时使用。

旧式同步串口软件打开错误方向、不存在的 COM 或阻塞写入时，容易“假死”。本项目的要求不是规避某一个软件，而是从架构上避免 UI 等待：

- 串口打开在后台线程；
- 连接有取消标志和超时；
- 过期的连接结果按 session id 忽略；
- 读写线程独立；
- 发送走有界 `sync_channel`；
- 关闭串口不会无限等待驱动。

## 3. 仓库结构

```text
README.md                     用户文档
HANDOVER.md                   本交接文档
rust-ui/                      当前 Rust + GPUI Kit 实现（包名 pulse-uart）
  src/main.rs                 应用状态（PulseUartApp）、启动入口、事件轮询与业务动作
  src/author_cards.rs         作者名片资源、SVG 预处理与非线性缓动曲线
  src/ui/                     模块化界面（chrome / debug_page / flash_page / about_page / helpers）
  src/backend.rs              串口打开、日志、筛选、收发
  src/model.rs                设置持久化（含旧版配置迁移）、INI 与 ProgramLogs 历史
  src/flash.rs                WHEELTEC BootLoader / IAP 协议
  src/stm_isp.rs              STM32 标准 USART ISP（FlyMcu V0.2188 兼容）
  assets/                     V4 图标、作者头像与名片 SVG 源资源（编译期内嵌）
  build.ps1                   MSVC Release 构建、测试、拷贝 dist
  build.rs                    Windows 资源嵌入
  app.rc                      图标和版本资源
  app.ico                     应用图标
dist/                         最终发布物、README 副本、SHA-256
src/                          旧 Win32/C++ 回退实现
resources/                    旧版资源
tests/                        旧版测试
build.ps1                     旧 C++ 构建脚本
CMakeLists.txt                旧 C++ 构建定义
```

`.git` 目录存在，但当前工作区大量文件处于未跟踪状态；本次工作没有提交 Git，也没有创建分支。

## 4. 技术栈与构建

### 4.1 Rust 依赖

`rust-ui/Cargo.toml` 主要依赖：

- `gpui-kit = "1"`：窗口、组件和主题；
- `serialport = "4.7"`：串口、DTR/RTS、8E1/8N1；
- `chrono`：时间戳；
- `regex`：显示筛选；
- `encoding_rs`：UTF-8 / GBK；
- `smol`：GPUI 异步定时轮询；
- `rfd = "0.15"`：文件对话框，当前使用 `AsyncFileDialog`；
- `serde` / `serde_json`：设置持久化；
- `embed-resource`：Windows 图标和版本资源。

### 4.2 构建环境

已验证工具链：

- Rust `stable-x86_64-pc-windows-msvc`
- Visual Studio Build Tools 2022 + MSVC
- Windows SDK `10.0.26100.0`
- `rustfmt` 已安装

### 4.3 构建命令

在仓库根目录执行：

```powershell
powershell -ExecutionPolicy Bypass -File .\rust-ui\build.ps1
```

脚本会：

1. 通过 `vcvars64.bat` 进入 MSVC x64 环境；
2. 执行 `cargo build --release --locked`；
3. 执行 `cargo test --locked`；
4. 复制 Release EXE 为 `dist\SerialLogStudio.exe`；
5. 复制 `README.md`；
6. 生成 `dist\SHA256SUMS.txt`。

只跑测试：

```powershell
cargo +stable-x86_64-pc-windows-msvc test --manifest-path .\rust-ui\Cargo.toml
```

如果 `dist\SerialLogStudio.exe` 正在运行，构建前需要关闭，否则文件可能被占用：

```powershell
Get-Process serial-log-studio -ErrorAction SilentlyContinue | Stop-Process -Force
```

## 5. 界面与状态架构

### 5.1 GPUI Kit 的真实组件

窗口没有照搬 Argus 的任务管理器内容，而是使用 GPUI Kit 的真实实现方式：

- `TitleBar`：34px 原生标题栏；
- `TabBar::underline()` + `Tab`：主导航和滑动下划线指示器；
- `EffectTransition`：切页时 220ms 淡入 + 6px 上滑；
- `Select`：端口、波特率、协议和模式；
- `Progress`：烧录进度和等待状态；
- `Button`、`Checkbox`、`Input`、`Textarea`、`uniform_list` 等。

页面切换不销毁后台线程，切页期间串口或烧录仍可继续。

### 5.2 页面索引

`Page`：

- `Debug = 0`
- `WiredFlash = 1`
- `WirelessFlash = 2`
- `About = 3`

`page_epoch` 每次切页递增，作为 `EffectTransition` 的动画 key。

### 5.3 应用状态

核心状态都在 `SerialLogApp`：

- `events_tx`：串口线程事件；
- `flash_tx`：WHEELTEC 烧录事件；
- `flash_rx`：在 `start_polling` 中与串口事件一起每 80ms 轮询；
- `active` / `pending_*`：串口会话；
- `history` / `visible` / `visible_snapshot`：日志显示和筛选；
- `flash_*`：进度、日志、取消标志和运行状态；
- 各种 `SelectState` 和输入状态。

### 5.4 设置

设置文件：

```text
%LOCALAPPDATA%\SerialLogStudio\settings-v2.json
```

`AppSettings` 使用 `#[serde(default)]`，旧设置缺少新字段时从 `Default` 填充。新增过回归测试，确认旧设置默认进入 FlyMcu 模式。

重要默认值：

- `wired_protocol = 1`：STM32 系统 BootLoader / FlyMcu 兼容；
- `wired_protocol = 0`：WHEELTEC BootLoader / IAP；
- `isp_baud = 115200`
- `isp_reset_isp_mode = 6`：DTR 高电平复位，RTS 高电平进 BootLoader；
- `isp_verify = true`
- `isp_run_after = false`
- `isp_write_default_options = true`
- `wired_baud = 256000`（WHEELTEC 有线默认）
- `wireless_baud = 256000`
- `wifi_host = 192.168.4.1`
- `wifi_port = 1`
- 默认导出目录：`<exe 目录>\log`

注意：用户提供的 `D:\Desktop\FlyMcu2188\FlyMcu2188Config.ini` 中实际配置为：

- `cbRtsDtrUsage->ItemIndex=3`；
- `cbSTMExecAfterFlash=1`；
- `cbVerify=1`；
- `cbSTMWriteOption=0`。

这些配置没有自动导入本软件。若现场表现与本软件默认值不同，先检查上述设置项。自动导入原版 INI 属于尚未实现的功能。

## 6. 串口调试实现

### 6.1 枚举和打开

`backend::list_ports()` 使用 `serialport::available_ports()`，生成带驱动信息的显示名，例如：

```text
COM5 — USB-SERIAL CH340
```

`open_session_async()` 在后台线程打开串口，主线程只保存：

- `pending_session_id`
- `pending_cancel`
- `opening = true`

过期 session 的 `Opened` / `OpenFailed` 会被忽略，防止用户取消后在另一个端口上“幽灵连接”。

### 6.2 串口参数

调试页支持：

- 数据位 5/6/7/8；
- 校验 None/Odd/Even；
- 停止位 1/2；
- 流控 None/RTSCTS/XONXOFF；
- 波特率从 1200 到 3,000,000。

读取超时约 100ms，写入超时约 800ms。串口线程对驱动错误会回传 `ReadError` / `SendError`。

### 6.3 日志格式与解析

- 文本模式逐行输出；
- 每行前缀：`[YYYY-MM-DD HH:MM:SS.mmm]`；
- CR/LF/CRLF 都识别；
- 无换行时按空闲时间断行；
- 单行缓冲上限 64KB，防止无限增长；
- UTF-8 / GB18030；
- 移除 ANSI 颜色控制序列；
- 其他不可见控制字符转义为 `\xNN`；
- HEX 模式按 16 字节一行：偏移、HEX、ASCII；
- `.log` 是带 UTF-8 BOM 的文本；
- 可选同名 `.bin` 保存原始字节。

默认日志示例：

```text
COM5_20261219_183012_345.log
COM5_20261219_183012_345.bin
```

同名毫秒冲突时追加 `_2`、`_3`。

### 6.4 显示筛选

`CompiledFilter` 支持：

- Include：多个关键字用 `|`；
- Exclude：多个关键字用 `|`；
- Regex：正则；
- 区分大小写开关。

筛选只重建 `visible`，不修改 `history`、`.log`、`.bin`。窗口只保留最近 4000 条。

### 6.5 发送

发送通过 `SessionControl::try_send` 进入有界队列，界面线程不直接调用阻塞写。

- 队列满：提示“发送队列已满”；
- 文本编码跟随当前 Encoding；
- HEX 支持 `AA BB`、`AA,BB,0x0C` 等；
- 末尾按选择的 CRLF/LF/CR 追加；
- 定时发送间隔 10–3,600,000ms；
- 关闭串口、内容变空、HEX 非法或串口错误会停止定时发送。

## 7. WHEELTEC 烧录协议

### 7.1 逆向来源

分析过四个 WHEELTEC 工具：

- `WHEELTEC串口助手.exe`
- `WHEELTEC串口调试助手.exe`
- `WHEELTEC 无线烧录助手.exe`
- `WHEELTEC 有线烧录上位机.exe`

两个烧录工具是 PyInstaller 打包的 Python 程序，入口分别对应无线 `demoV2.0.pyc` 与有线 `rio_flash.pyc`。核心协议相同。

### 7.2 常量和流程

```text
SOH = 0x01
STX = 0x02
SHX = 0x03
EOT = 0x04
ACK = 0x06
NAK = 0x15
HAND_C = 'C' = 0x43
RESET_SUCCESS = 0xEE
STM32_RUN_APP = 0xCC
WRITE_FLASH_ERROR = 0x55
BIN_OVER_FLASH = 0x66
BIN_NAME_OVER = 0x77
ERASE_FLASH_ERROR = 0x88
GET_ZERO_BIN = 0x99
PACK_CRC_ERROR = 0xAA
```

流程：

1. 打开串口 / 蓝牙 SPP COM / Wi-Fi TCP；
2. 有线或蓝牙发送 `reset`，等待 `0xEE`；
3. 发送 `boot`，等待 `'C'`；
4. 发送 133 字节头：
   - `[SOH, 0, 0xFF]`
   - 128 字节固件头：ASCII 名称 + NUL + ASCII 十进制大小 + NUL，余下填 0；
   - 2 字节 XMODEM CRC16，高字节在前；
5. 数据包：
   - 类型 SOH/STX/SHX；
   - 包号从 1 到 255 后回到 1；
   - 第三字节 `255 - 包号`；
   - 不够用 `0xFF` 补齐；
   - 末尾 XMODEM CRC16；
6. 每包等待 ACK，收到 NAK / `0xAA` 重发；
7. 两次 EOT 结束。

支持分包：

- `2K`，默认；
- `1K`；
- `128 bytes`。

### 7.3 无线差异

- 蓝牙：直接复用 Windows 已配对 SPP 的 COM 口，不另开 RFCOMM；
- Wi-Fi：TCP，默认 `192.168.4.1:1`，直接 `boot`，不发送 `reset`；
- 模块名称和 MAC 输入只用于识别和日志，不参与底层链路选择。

### 7.4 当前定位

WHEELTEC 协议保留为可选模式：

- 有线页协议选择 `WHEELTEC BootLoader / IAP`；
- 只接受 `.bin`；
- 默认 256000；
- 无线页仍全部使用 WHEELTEC 协议。

## 8. STM32 系统 BootLoader / FlyMcu 兼容

### 8.1 逆向来源与版本

最初分析 `D:\Downloads\FlyMcu.exe`（V0.188），之后按用户提供的 `D:\Desktop\FlyMcu2188\FlyMcu2188.exe` 合入 V0.2188 修订。

V0.2188 版本说明原文的核心意思：

- 2023-04-01 推出；
- 由轮趣科技资助更新；
- 兼容 V0.188 功能；
- 修复 2022 年以后 F4 芯片下载时的保护 / 锁片问题。

### 8.2 串口参数与手动控制

- 固定 `8 数据位、偶校验、1 停止位（8E1）`；
- 默认 115200；
- 保留 FlyMcu 13 种 RTS/DTR 组合；
- 默认第 7 项（内部索引 6）：
  `DTR 高电平复位，RTS 高电平进 BootLoader`；
- 支持不用 RTS/DTR 的手动 BOOT0 模式。

13 种内部枚举 `ResetIspMode` 与 FlyMcu 菜单顺序一一对应：

```text
0  不使用 RTS 和 DTR
1  DTR 低电平复位，不用 RTS
2  DTR 低电平复位，RTS 低电平进 BootLoader
3  DTR 低电平复位，RTS 高电平进 BootLoader
4  DTR 高电平复位，不用 RTS
5  DTR 高电平复位，RTS 低电平进 BootLoader
6  DTR 高电平复位，RTS 高电平进 BootLoader
7  RTS 低电平复位，不用 DTR
8  RTS 低电平复位，DTR 低电平进 BootLoader
9  RTS 低电平复位，DTR 高电平进 BootLoader
10 RTS 高电平复位，不用 DTR
11 RTS 高电平复位，DTR 低电平进 BootLoader
12 RTS 高电平复位，DTR 高电平进 BootLoader
```

### 8.3 标准协议

按 ST AN3155：

```text
SYNC = 0x7F
ACK  = 0x79
NACK = 0x1F

GET_VERSION       0x01
GET_ID            0x02
READ_MEMORY       0x11
GO                0x21
WRITE_MEMORY      0x31
ERASE             0x43
EXTENDED_ERASE    0x44
READOUT_UNPROTECT 0x92
```

所有命令先发送 `[cmd, !cmd]`，再读 ACK。地址为 4 字节大端 + XOR 校验；写入数据附带 XOR 校验。

### 8.4 Flash 读取与写入

- `READ_MEMORY` 每块最多 256 字节；
- `WRITE_MEMORY` 每块最多 256 字节；
- 写入地址和长度必须 4 字节对齐；
- 末块用 `0xFF` 补齐到 4 字节；
- 写入前执行全片擦除：
  - F1：`ERASE 0x43 + FF FF`；
  - F4：`EXTENDED_ERASE 0x44 + FF FF`；
- erase ACK 最长等待 120 秒，因为 F4 全片擦除可能很慢；
- 每次读写都检查取消标志。

### 8.5 芯片识别

当前支持：

- STM32F1 常见 PID：`0x410/0x412/0x414/0x418/0x420/0x428/0x430`；
- STM32F4 常见 PID：`0x413/0x419/0x421/0x423/0x431/0x433`。

地址：

```text
F1 Flash Size  = 0x1FFFF7E0
F1 UID         = 0x1FFFF7E8
F1 OptionBytes = 0x1FFFF800

F4 Flash Size  = 0x1FFF7A22
F4 UID         = 0x1FFF7A10
F4 OptionBytes = 0x1FFFC000
```

未知 PID 会明确拒绝，不会把不认识的芯片当 F1/F4 盲写。

### 8.6 固件格式

`stm_isp::load_firmware` 支持：

- 原始 BIN：基址固定 `0x08000000`；
- Intel HEX：
  - 支持类型 00/01/02/03/04/05；
  - 验证行长、字节数和校验和；
- Motorola S19/SREC：
  - S1/S2/S3 数据；
  - S0/S5/S6/S7/S8/S9 忽略；
  - 验证计数与校验和。

多个片段会合成从最低地址到最高地址的 dense 镜像，中间空洞填 `0xFF`。镜像跨度上限 16MB；最终还必须位于当前芯片 Flash 范围内。

### 8.7 编程流程

1. 加载并解析固件；
2. 打开 8E1 串口；
3. 按 DTR/RTS 模式复位并进入 BootLoader；
4. 发送 `0x7F`，等待 ACK；
5. 读取 BootLoader 版本、PID、Flash、UID、选项字节；
6. 擦除；
7. 256 字节一块写入；
8. 可选回读校验，报告准确不一致地址；
9. 可选写 F1 默认选项字节：

```text
A5 5A FF 00 FF 00 FF 00 FF 00 FF 00 FF 00 FF 00
```

F1 RDP 默认 `0xA5`，其余 USER/Data/WRP 全 `FF`。

10. 可选 `GO 0x08000000`；
11. 恢复 BOOT0 控制线到“从主 Flash 启动”状态。

F4 选项字节布局与 F1 不同，因此：

- 不会自动写 F4 选项字节；
- 普通 F4 编程、校验、清芯片、读 FLASH、GO 不受影响；
- 日志会说明跳过自动写入。

## 9. FlyMcu V0.2188 修订的合入细节

### 9.1 关键反汇编结论

对比 V0.188 与 V0.2188：

- V0.2188 的芯片表给 F4 使用的选项字节地址是 `0x1FFFC000`；
- 旧实现中本软件曾误猜为 `0x1FFF7800`，已修正；
- V0.2188 在读取选项字节失败 / 检测到 RDP 时，会走单独的读保护恢复路径；
- F4 恢复使用 `READOUT_UNPROTECT (0x92, 0x6D)`；
- 该命令有两个阶段：
  - 第一个 ACK：命令被接受；
  - 第二个 ACK：芯片内部全片擦除完成后返回，可能需要几十秒；
- V0.2188 还有 `READOUT_PROTECT (0x82, 0x7D)`、WRP 擦除等恢复菜单，本软件只自动执行与下载安全相关的恢复，不会主动开启读保护。

### 9.2 当前 F4 读保护恢复

`read_device_info()` 读取 F4 选项字节：

- RDP 首字节 `0xAA`：Level 0，未保护；
- `0xCC`：Level 2，不可解除；
- 其他值：Level 1，可尝试解除；
- 如果选项字节读失败，也记为“可能受保护”。

在以下操作前，如果 `DeviceInfo.needs_f4_unprotect()` 为真：

- 编程；
- 清芯片。

程序会自动：

1. 记录“检测到 STM32F4 读保护”；
2. 发送 `0x92 0x6D`；
3. 读取第一 ACK；
4. 最多等待 120 秒读取第二 ACK；
5. 芯片完成全片擦除后继续原操作。

注意：这是破坏性操作，会清空主 FLASH，但这是解除 RDP Level 1 的协议要求。

### 9.3 独立解除保护按钮

STM32 ISP 页面有四个辅助按钮：

- 读器件；
- 清芯片；
- 解除保护；
- 读 FLASH。

“解除保护”执行与上面相同的 `0x92` 流程。

- Level 1：通常可解除；
- Level 2（`0xCC`）：NACK，错误信息说明不可解除。

读 FLASH 前如果 `read_protected=true`，会直接拒绝并提示先解除保护，避免重复发无效 READ。

## 10. 界面细节和历次样式修正

### 10.1 标题栏

最初用户认为中文副标题和英文标题混排割裂，最后去掉副标题，只保留：

- 20px 蓝色圆角方块，内写 9.5px `SL`；
- 14px semibold `SerialLog Studio`；
- 当前仅调试页显示顶部筛选输入框；
- 右侧浅/深主题切换。

### 10.2 导航和页面

- 顶部 4 个 TabBar 标签；
- 选中下划线滑动；
- 页面切换淡入 + 上滑；
- 右侧状态 pill；
- 底部状态栏显示当前页面状态、进度和连接状态。

### 10.3 有线页布局

有线页左栏宽度最终为 `432px`，确保完整的 DTR/RTS 文案不被截断。

页面曾出现的问题：

1. 无线页内容太长，底部“开始烧录”被挤出：改为中间参数区滚动、底部操作按钮固定；
2. DTR/RTS 和端口文字截断：曾临时缩写，用户明确要求恢复完整文字；最终通过加宽左栏恢复完整文案；
3. 串口和波特率并排导致端口截断：改成上下两行，占满整列；
4. 端口空列表曾缩写为“未发现串口”，后恢复为“未发现串口（点击刷新）”。

当前完整文案包括：

- `DTR 高电平复位，RTS 高电平进 BootLoader`
- `写入 FlyMcu 默认选项字节（STM32F1）`
- `DTR / RTS 复位与进 BootLoader 方式`

### 10.4 协议下拉映射事故

曾经协议下拉的显示索引和内部语义反了：

- 内部 `wired_protocol=1` 表示 STM32 ISP；
- 但下拉直接用 `1` 作为索引，导致选中了第二项 WHEELTEC；
- 页面却按 STM32 ISP 渲染，造成“文字显示 WHEELTEC、内容却是 STM32”的割裂。

已用两个 helper 修复并有测试：

```text
STM32 ISP -> value 1 -> select index 0
WHEELTEC  -> value 0 -> select index 1
```

### 10.5 默认 DTR/RTS 选择事故

曾误把内部索引 12 当默认值，实际 FlyMcu 默认是：

`DTR 高电平复位，RTS 高电平进 BootLoader`

对应内部索引 6。已修正 `ResetIspMode::default()` 和 `AppSettings::default()`，并加测试。

## 11. 文件对话框闪退修复

### 11.1 现象

点击“选择固件”时程序直接 panic：

```text
RefCell already borrowed
attempted mutable App borrow
```

### 11.2 根因

原实现从 GPUI `on_click` 回调中直接调用同步：

```rust
rfd::FileDialog::new().pick_file()
```

Windows 原生文件对话框启动自己的消息循环，消息重入 GPUI，而点击回调仍持有可变 `App` 借用，最终触发 RefCell 重借 panic。

### 11.3 修复

所有界面发起的 `rfd::FileDialog` 都改成 `rfd::AsyncFileDialog`，通过 `cx.spawn(...).await` 等待：

- 选择固件；
- 选择导出目录；
- 读 FLASH 的保存文件对话框。

对话框返回后通过 `this.update(cx, ...)` 更新实体。还增加了防御：

- 对话框返回时如果已有烧录运行，忽略过期结果；
- `begin_isp` 自身也检查 `flash_running`。

已实际点击“选择固件”验证，文件对话框正常出现、进程存活。

## 12. 杀毒误报控制

为降低误报，项目遵循：

- Rust 原生单 EXE，不依赖 Python、.NET、WebView；
- 不使用 UPX、自解压、运行时释放、反射加载或混淆；
- 不申请管理员权限；
- 不安装服务、驱动、计划任务、启动项；
- 不写注册表；
- 默认不做后台联网/遥测/自动更新；
- Wi-Fi 烧录只有在用户点击后才连接用户填写的 TCP 端点；
- 嵌入图标、版本资源和 manifest；
- 保留可审计源码与构建脚本。

不能承诺所有杀毒引擎绝对零误报。正式对外分发建议做 Authenticode 签名和时间戳，不要加壳。

## 13. 测试与验证记录

### 13.1 当前自动化测试：16 项

覆盖：

- 串口 HEX 格式化；
- 行重装、CR/LF/CRLF；
- 文本控制字符清理；
- 发送载荷换行；
- 筛选 Include/Exclude/Regex/大小写；
- WHEELTEC CRC16；
- WHEELTEC 固件头；
- WHEELTEC 数据包编号与补位；
- FlyMcu 13 种模式映射与完整文案；
- Intel HEX 扩展线性地址；
- Intel HEX 空洞填 `0xFF`；
- S19 解析；
- F1 默认选项字节；
- 旧设置迁移；
- 协议下拉索引映射；
- V0.2188 F4 选项地址与 `0x92` 恢复条件。

### 13.2 已完成的实际运行检查

- 主界面、导航和 4 个页面可打开；
- 有线 WHEELTEC 与 STM32 ISP 页面布局检查；
- 无线蓝牙 / Wi-Fi 两种模式切换；
- 深色/浅色主题基础检查；
- 使用假固件连接不可达 `192.168.4.1:1`：
  - 点击后约 460ms 内 UI 仍响应；
  - 5 秒超时后恢复按钮；
  - 错误进入日志；
  - UI 未卡死；
- 点击“选择固件”：
  - 原生文件对话框出现；
  - 进程未崩溃；
- 完整 FlyMcu 文案和 4 个辅助按钮在 432px 左栏中完整显示。

### 13.3 尚未完成的硬件验证

当前环境没有连接真实 STM32、USB-TTL、蓝牙模块或 WHEELTEC 无线模块，因此未做真实板子的端到端烧录。

发版或交付使用前，必须至少用目标板验证：

1. 串口调试接收、发送、筛选、日志；
2. FlyMcu 模式进入 BootLoader；
3. 读 PID / Flash / UID；
4. 全片擦除；
5. HEX/BIN 编程；
6. 回读校验；
7. GO 运行；
8. F4 RDP Level 1 自动 `0x92` 恢复；
9. WHEELTEC 有线 / 蓝牙 / Wi-Fi 烧录。

## 14. 已知限制与未移植功能

### 14.1 FlyMcu

已移植核心 STM32 有线烧录流程，但未移植：

- RamIsp；
- 连续换片烧录；
- 自动增量序列号；
- 代码反拷贝 / 序列化 DLL；
- 下载次数设置；
- 手持编程器；
- STM8、NXP ISP、MSP430 等非 STM32 页面；
- 原版商业注册、升级、网站菜单；
- 完整 F1/F2/F4 选项字节可视化编辑对话框；
- F4 自动写选项字节；
- 原版 WRP 擦除菜单的全部细节。

F1 只提供“写 FlyMcu 默认选项字节”这一核心默认选项。

F4 的 Level 1 恢复已实现，Level 2 明确拒绝；WRP 单独解除仍需借助验证或后续扩展。

### 14.2 WHEELTEC

- Wi-Fi 模式只实现 WHEELTEC BootLoader TCP，不是通用网络烧录器；
- 蓝牙模式依赖 Windows 已配对 SPP COM，不自行做 RFCOMM 连接；
- 模块名/MAC 仅作识别记录。

### 14.3 应用层面

- 设置不会自动导入原版 FlyMcu `FlyMcu2188Config.ini`；
- 不记录密钥，不需要管理员；
- UI 进度对“读器件 / 擦除 / 解除保护”阶段可能主要显示不确定进度条，只有编程/读 Flash 有明确分块；
- 单文件未签名，仍可能被个别安全产品启发式误报；
- 旧 C++ 实现与当前 Rust 实现可能在功能和界面细节上不同，以 Rust 版本为准。

## 15. 后续接手建议

### 15.1 修改前

1. 先阅读 `rust-ui/src/stm_isp.rs` 和 `rust-ui/src/main.rs` 的相关页方法；
2. 检查当前 `%LOCALAPPDATA%\SerialLogStudio\settings-v2.json`，避免把用户已保存配置误当默认值；
3. 保留用户关于“只在需要时启用电脑操控、用完立即退出”的偏好；
4. 不主动 `git commit` 或创建分支，除非用户明确要求。

### 15.2 改协议时

- 所有延时等待必须可取消；
- 串口读写超时必须有界；
- F4 擦除 / 解除保护第二 ACK 需要长超时；
- 不主动写 F4 选项字节；
- 对未知 PID 拒绝盲写；
- 修改常量、ACK 流程或地址后补充单元测试；
- 真实硬件验证前，不要把静态推断描述为“已保证不锁片”。

### 15.3 改 UI 时

- 优先使用 GPUI Kit 原生组件；
- 页面左栏宽度 432px 是当前完整文案的基准；
- 文件对话框必须使用 `AsyncFileDialog`，不要在 click 回调中同步调用 `rfd::FileDialog`；
- 烧录按钮尽量固定在滚动参数区之外；
- 不要在动画/切换页面时销毁正在运行的后台线程。

### 15.4 发版前

1. `Get-Process serial-log-studio ... Stop-Process`；
2. 运行 `rust-ui\build.ps1`；
3. 确认 16 项或更多测试通过；
4. 启动最终 `dist\SerialLogStudio.exe` 做冒烟；
5. Defender 自定义扫描；
6. 核对版本资源、大小、SHA-256；
7. 更新本文档和 `README.md`。

## 16. 关键逆向资料位置

分析 WHEELTEC 时曾在系统临时目录生成过反汇编和 PyInstaller 解包结果，例如：

```text
%TEMP%\wheeltec-extract\
%TEMP%\wheeltec-extract\wifi_demoV2.disasm.txt
%TEMP%\wheeltec-extract\rio_flash.disasm.txt
```

分析 FlyMcu 时生成过字符串：

```text
%TEMP%\flymcu-strings-a.txt
%TEMP%\flymcu188-strings-a.txt
%TEMP%\flymcu2188-strings-a.txt
```

这些临时文件可能在清理系统临时目录后消失，不应作为唯一知识源；本交接文档和源码中的常量、注释及测试才是当前有效结论。

## 17. 最终交付检查表

- [x] Rust + GPUI Kit 四页界面
- [x] 串口日志、时间戳、换行、HEX、RAW、筛选、发送、定时发送
- [x] 蓝牙 SPP COM 防卡死体系
- [x] WHEELTEC 有线 / 蓝牙 SPP / Wi-Fi TCP
- [x] FlyMcu V0.188 核心 STM32 ISP
- [x] FlyMcu V0.2188 F4 修订与读保护恢复
- [x] 异步文件对话框，修复 RefCell 闪退
- [x] 单文件 Release EXE
- [x] 16 项自动化测试通过
- [x] Defender 扫描无威胁
- [ ] 真实 STM32 / 蓝牙 / 无线模块端到端硬件烧录验证

