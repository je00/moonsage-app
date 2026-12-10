// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。Windows（Z9c）、Linux（92）上 MoonSage 的几处说法和 macOS 不同（Windows 是 Z9c）：UAC 弹框代替管理员密码、Administrators 组、
// 管理员终端里管服务、WFP 代替 pf、服务跟着安装程序装。文案键带 Win 后缀的是 Windows 那一份，调用处用这里挑。
import getSystem from '@/utils/get-system'

export const IS_WINDOWS = getSystem() === 'windows'

/** Linux 电脑版（92，moonsage 仓库 linux-desktop-方案.md）：pkexec 弹框、sudo 组、nft、deb 装卸。 */
export const IS_LINUX = getSystem() === 'linux'

/** 内核名：Linux 上叫 moonsage-mihomo（92 E6，和 Clash Verge 的 deb 并存），别的平台 verge-mihomo。 */
export const CORE_NAME = IS_LINUX ? 'moonsage-mihomo' : 'verge-mihomo'
