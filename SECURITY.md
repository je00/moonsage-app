# 安全策略 / Security Policy

## 报告安全漏洞 / Reporting a Vulnerability

**请勿在公开 Issue 或 Pull Request 中披露未修复的安全漏洞。**

如果你在 MoonSage Desktop、特权服务（`crates/clash-verge-service-ipc`）、本地控制口交互、断网保护或自动更新验签流程中发现安全问题，请通过私密渠道报告：

- **GitHub Security Advisories（推荐）**：前往 <https://github.com/je00/moonsage-app/security/advisories/new> 提交私密报告。

**Please do not report security vulnerabilities in public issues or pull requests.**

Report vulnerabilities privately through GitHub Security Advisories at <https://github.com/je00/moonsage-app/security/advisories/new>.

提交报告时请尽量包含：
- 受影响的平台、版本或提交号；
- 复现步骤或最小 PoC；
- 潜在影响评估（权限提升、更新包验签绕过、断网保护泄漏、本地凭据泄露等）。

维护者（`je00`）会在收到报告后尽快确认并协调修复与发布。

## 安全范围 / Scope

重点安全边界包括：
- 提权安装、卸载与特权服务（macOS LaunchDaemon、Windows 服务、Linux polkit / systemd）；
- 应用自动更新的 minisign 签名与版本防降级校验（`requireSignedVersion`）；
- 客户端内嵌资源摘要核对与本机 `moonsaged` 控制口通信；
- 代理模式下的断网保护与退出清理路径。

## 隐私提醒 / Privacy Reminder

提交普通 Bug 报告与日志前，**请务必检查并脱敏**：日志与配置文件可能包含代理服务器地址、订阅令牌、WebDAV 凭据及访问目标域名，切勿直接公开上传。
