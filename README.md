<h1 align="center">
  <img src="./src-tauri/icons/icon.png" alt="MoonSage" width="128" />
  <br>
  MoonSage Desktop
  <br>
</h1>

<h3 align="center">
  <a href="https://github.com/je00/moonsage">MoonSage</a> 自建内网与代理套件桌面端，基于 <a href="https://github.com/clash-verge-rev/clash-verge-rev">Clash Verge Rev</a> 派生。
</h3>

[简体中文](README.md) · [English](README.en.md) · [安装包下载](https://github.com/je00/moonsage-app/releases) · [服务端开源部署指南](https://github.com/je00/moonsage/blob/main/docs/deploy-guide.md)

## 功能与特性

MoonSage Desktop 在 Clash Verge Rev 的基础上集成 MoonSage 内网管理体验，通过本机控制口与随包附带的守护进程 `moonsaged`（来自 [je00/moonsage](https://github.com/je00/moonsage) `client/`）通信：

- **AWG + P2P 低延时打洞直连**：在「内网」页与首页「内网」卡查看隧道线路（UDP / TCP 自动切换）与设备列表；两台已配对设备条件允许时自动建立 **AWG P2P 低延时打洞直连**，无法直连时自动回退经服务端转发。
- **三层渐进部署**：
  1. **纯内网模式**（无域名裸 VPS 即可使用）：扫码或粘贴登记码一键配对入网（支持无域名公网 IP HTTPS 或离线档案导入），日常上网走设备自身网络；未配置代理时断网保护界面明确置灰并提示原因。
  2. **单机代理模式**：配合服务端自带的 VLESS REALITY 出站自动配置订阅，无需第三方机场或独立出口，并解锁断网保护防泄漏。
  3. **多跳进阶模式**：按需在服务端叠加第三方机场、多出口与自定义分流/DNS 规则，桌面端自动同步档案与订阅。
- **支持平台**：
  - **macOS**：Apple 芯片（`aarch64.dmg`）与 Intel（`x64.dmg`）
  - **Linux**：x86_64（`amd64.deb`）与 ARM64（`arm64.deb`），支持 Ubuntu 24.04 / Debian 13 起
  - **Windows**：x64（`x64-setup.exe`）
- **多语言与自动更新**：界面支持 14 种语言（MoonSage 新增文案提供中英双语，其余语言回退英文）；内置验签自动更新（默认关闭自动检查，支持设置可选更新镜像，更新包须通过 minisign 公钥与版本签名校验）。

## 安装包签名与校验

### 签名现状与系统放行

- **Windows（未代码签名）**：Windows 安装包（`MoonSage_<版本>_x64-setup.exe`）**没有代码签名**，首次运行会触发 SmartScreen 提示「Windows 已保护你的电脑」。请先按下方核对 `SHA256SUMS`，确认一致后点击 **「更多信息」→「仍要运行」**。
- **macOS（0.8.0 起已签名、公证）**：`.dmg` 和里面的 App 用 Apple Developer ID 签名（Team ID `AFN2B7QTQS`）并经过 Apple 公证。从浏览器下载后打开 `.dmg`，把 `MoonSage` 拖入「应用程序」再双击；系统问是否打开从互联网下载的 App 时点「打开」，不用另外放行。
  - 0.7.0 没有签名和公证，第一次打开会被系统拦下：先核对 `SHA256SUMS`，双击一次，再到 **「系统设置」→「隐私与安全性」** 点 MoonSage 那条的 **「仍要打开」**（命令行：`xattr -dr com.apple.quarantine /Applications/MoonSage.app`）。
- **Linux**：`.deb` 包提供 `SHA256SUMS` 与 GitHub 构建来源证明。

### 核对 `SHA256SUMS` 与构建来源证明

从 [Releases](https://github.com/je00/moonsage-app/releases) 同时下载安装包与同版本的 `SHA256SUMS` 到同一目录：

```bash
# macOS
shasum -a 256 --ignore-missing -c SHA256SUMS

# Linux
sha256sum --ignore-missing -c SHA256SUMS
```

Windows（PowerShell，将输出与 `SHA256SUMS` 对应行比对，不区分大小写）：

```powershell
(Get-FileHash .\MoonSage_<版本>_x64-setup.exe -Algorithm SHA256).Hash
```

使用 GitHub CLI 核验构建来源证明：

```bash
gh attestation verify <安装包文件> --repo je00/moonsage-app
```

### 团队角色

当前项目的代码作者、代码审查与发布批准均由维护者 **`je00`** 担任。

### 隐私说明

MoonSage Desktop **不收集任何遥测、统计或崩溃数据**，所有配置、密钥与日志仅保存在本机。按代码实际行为，程序会连接：

- **用户自己的服务端与代理配置**：用户指定的 MoonSage 服务端（经本机 `moonsaged` 控制口）、用户配置的代理节点、订阅链接、DNS 与可选 WebDAV 备份服务器；
- **应用更新检查**：默认关闭自动检查；用户手动检查或启用后，连接 GitHub Releases（`je00/moonsage-app`）以及用户在设置中填写的可选镜像地址；
- **首页 IP 信息卡**：仅在首页处于可见状态时查询公共 IP 回显接口（详见 [PRIVACY.md](./PRIVACY.md) 第 4.5 节与第 6 节关闭/规避说明）。

完整网络连接与本机数据说明见 [PRIVACY.md](./PRIVACY.md)。

## 本地开发与构建

完成 [Tauri 环境准备](https://tauri.app/start/prerequisites/) 后：

```shell
HUSKY=0 pnpm install --frozen-lockfile
pnpm run prebuild
pnpm dev
```

运行测试与检查（与公开 CI 一致）：

```shell
pnpm test
scripts/moonsage-check.sh --all
```

更多说明见 [CONTRIBUTING.md](./CONTRIBUTING.md) 与 [SECURITY.md](./SECURITY.md)。相对上游的修改清单见 [MOONSAGE-CHANGES.md](./MOONSAGE-CHANGES.md) 与 [crates/clash-verge-service-ipc/MOONSAGE-CHANGES.md](./crates/clash-verge-service-ipc/MOONSAGE-CHANGES.md)。

## 致谢

MoonSage Desktop 基于 [Clash Verge Rev](https://github.com/clash-verge-rev/clash-verge-rev)（GPL-3.0）派生，后者构建于以下开源项目之上：

- [zzzgydi/clash-verge](https://github.com/zzzgydi/clash-verge)
- [tauri-apps/tauri](https://github.com/tauri-apps/tauri)
- [MetaCubeX/mihomo](https://github.com/MetaCubeX/mihomo)
- [vitejs/vite](https://github.com/vitejs/vite)

## 许可证

本项目遵循 **GNU General Public License v3.0 (GPL-3.0)** 协议，详见 [LICENSE](./LICENSE)。
