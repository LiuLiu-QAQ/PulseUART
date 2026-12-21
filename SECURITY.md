# 安全政策 / Security Policy

## 支持版本 / Supported Versions

| 版本 | 是否维护安全修复 |
| --- | --- |
| `2.x`（最新 Release） | 是 |
| `< 2.0` | 否 |

## 校验发布物完整性 / Verifying Release Binaries

自后续 GitHub Actions 自动发布起，官方 Release 二进制均由本仓库公开源码在干净的 Windows 云端 runner 上自动构建（manifest 为 `asInvoker`，默认离线运行）。

1. **SHA-256 校验**（下载 `PulseUART.exe` 与 `SHA256SUMS.txt` 到同一目录）：
   ```powershell
   Get-FileHash .\PulseUART.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```
2. **GitHub 构建溯源校验（Artifact Attestation）**（需安装 [GitHub CLI](https://cli.github.com/)）：
   ```powershell
   gh attestation verify .\PulseUART.exe --owner LiuLiu-QAQ
   ```

> **代码签名说明**：当前项目尚未接入商业 EV/OV 代码签名证书或 SignPath 证书，Windows SmartScreen 可能会提示“未知发布者”。请务必仅从本仓库 **[GitHub Releases](https://github.com/LiuLiu-QAQ/PulseUART/releases)** 下载，并配合上述校验确认文件来源。

## 安全边界 / Security Scope

- 程序默认离线运行，不收集遥测数据，不内置自动更新或远程脚本执行。
- 仅在用户主动操作时访问选中的串口、固件文件或本地日志目录。
- 配置文件保存在 `%LOCALAPPDATA%\PulseUART\settings-v2.json`。
- STM32 烧录中的高危操作（全片擦除、读/写保护切换、写入选项字节）默认启用二次确认，误操作仍可能影响目标芯片数据，请在实机上谨慎验证。

## 报告漏洞 / Reporting a Vulnerability

- 如发现安全漏洞，请优先通过本仓库 **Security → Report a vulnerability**（GitHub Private Vulnerability Reporting）私密提交，或若未开启该功能，请在 [Issues](https://github.com/LiuLiu-QAQ/PulseUART/issues) 发起不含敏感复现细节的联系请求。
- 请勿在公开 Issue 中直接贴出未修复的安全漏洞利用代码或个人隐私数据。
