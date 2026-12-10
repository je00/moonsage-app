// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11。上游功能在 MoonSage 里关掉的开关，集中在这里，以后要打开改这一处。

// 自动更新：上游的更新地址会把 MoonSage「更新」成 Clash Verge，Z8c 关掉；oss-ci-release-signing 起打开，清单取自己的
// je00/moonsage-app 发布（tauri.conf.json 的 plugins.updater、设置里的更新镜像），用自己的公钥验签。
export const MOONSAGE_UPDATES_ENABLED = true
