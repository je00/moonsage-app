// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-11；2026-12 换成 App 图标造型（弯月加三点连线星座，坐标取 App 图标的 64 单位）。出托盘图标：
// 内网 UDP 弯月加星座，TCP 满月内嵌镂空星座（星座和 UDP 时一样大），断开变灰（单色半透明、彩色灰底）；切换中由托盘在 UDP、TCP 两张之间交替。
// 上网方式靠外框：普通无框、系统代理圆角虚线框、TUN 圆角实线框。单色是透明底模板图（系统按菜单栏深浅着色），
// 彩色统一 App 原版深蓝 #071727 圆角底、浅色 #e1eaf6 前景。Z8c 方案第一节 2。
// 用法（只在 macOS 上跑，用系统自带的 sips 把 SVG 转 PNG）：node scripts/moonsage-icons.mjs
// 出到 src-tauri/icons/moonsage/tray-<udp|tcp|down>-<common|sys|tun>-<mono|color>.png，图进仓库。
// 顺带把窗口网页小图标 src/assets/image/logo.ico（上游文件）换成 App 图标：32 用 src-tauri/icons/32x32.png，
// 16 由 src-tauri/icons/icon.png 缩，拼成内嵌 PNG 的 ico。
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const ROOT = path.resolve(import.meta.dirname, '..')
const OUT = path.join(ROOT, 'src-tauri/icons/moonsage')
const SIZE = 44 // 菜单栏 22 pt，按 2 倍出
const C = SIZE / 2

// App 图标（src/assets/image/icon_light.svg）的 64 单位图形；线宽、星点按小尺寸加粗过
const MOON =
  'M27 4C13 7 4 19 4 33c0 17 13 28 29 27 5 0 10-2 14-5C29 59 15 47 15 31c0-12 4-20 12-27Z'
const TRIANGLE = 'm29 34 20-24 11 39-31-15Z'
const STARS = [
  [29, 34, 3.9],
  [49, 10, 4.6],
  [60, 49, 4.8],
]
const MOON_CENTER = [34.4, 32.0] // 弯月加星座整体的中心
const STARS_CENTER = [47.0, 31.0] // 星座自己的中心（TCP 满月里用）
const FULL_MOON_R = 30.2

// 缩放：[单色|彩色][无框|有框]
const SCALE = { mono: [0.58, 0.49], color: [0.55, 0.46] }

const PALETTE = {
  mono: { bg: null, fg: '#000', line: 0.85 },
  color: { bg: '#071727', fg: '#e1eaf6', line: 0.8 },
  'down-color': { bg: '#5a6976', fg: '#c6d2dc', line: 0.72 },
}

// 外框：单色贴边、彩色画在深蓝底里面；虚线四边各两段、对称
const FRAME = {
  mono: {
    x: 2.5,
    size: 39,
    rx: 9.5,
    width: 2.6,
    dash: '9.4 8.0613',
    offset: 12.1613,
  },
  color: {
    x: 4.2,
    size: 35.6,
    rx: 8,
    width: 2.0,
    dash: '8.4 7.6832',
    offset: 10.4832,
  },
}

const place = ([x, y], s) =>
  `translate(${C} ${C}) scale(${s}) translate(${-x} ${-y})`

function constellation(fill, line, width = 2.1) {
  const dots = STARS.map(
    ([x, y, r]) => `<circle cx="${x}" cy="${y}" r="${r}" fill="${fill}"/>`,
  )
  return (
    `<path d="${TRIANGLE}" fill="none" stroke="${fill}" stroke-width="${width}" stroke-linejoin="round" opacity="${line}"/>` +
    dots.join('')
  )
}

function figure(state, style, s) {
  const p =
    PALETTE[state === 'down' && style === 'color' ? 'down-color' : style]
  if (state !== 'tcp')
    return `<g transform="${place(MOON_CENTER, s)}"><path d="${MOON}" fill="${p.fg}"/>${constellation(p.fg, p.line)}</g>`
  // TCP：满月里挖出星座。单色用遮罩挖成透明，彩色用底色画
  const disc = `<circle cx="${C}" cy="${C}" r="${(FULL_MOON_R * s).toFixed(3)}" fill="${p.fg}"`
  const stars = (fill) =>
    `<g transform="${place(STARS_CENTER, s)}">${constellation(fill, 1, 2.4)}</g>`
  if (style === 'mono')
    return (
      `<mask id="cut" maskUnits="userSpaceOnUse" x="0" y="0" width="${SIZE}" height="${SIZE}">` +
      `<rect width="${SIZE}" height="${SIZE}" fill="#fff"/>${stars('#000')}</mask>${disc} mask="url(#cut)"/>`
    )
  return `${disc}/>${stars(p.bg)}`
}

function frame(kind, style, fg) {
  if (kind === 'common') return ''
  const f = FRAME[style]
  const dash =
    kind === 'sys'
      ? ` stroke-dasharray="${f.dash}" stroke-dashoffset="${f.offset}" stroke-linecap="round"`
      : ''
  return `<rect x="${f.x}" y="${f.x}" width="${f.size}" height="${f.size}" rx="${f.rx}" fill="none" stroke="${fg}" stroke-width="${f.width}"${dash}/>`
}

function svg(state, kind, style) {
  const p =
    PALETTE[state === 'down' && style === 'color' ? 'down-color' : style]
  const s = SCALE[style][kind === 'common' ? 0 : 1]
  const bg = p.bg
    ? `<rect x="2" y="2" width="40" height="40" rx="10" fill="${p.bg}"/>`
    : ''
  const body = bg + figure(state, style, s) + frame(kind, style, p.fg)
  const dim = state === 'down' && style === 'mono' ? ` opacity="0.36"` : ''
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${SIZE}" height="${SIZE}" viewBox="0 0 ${SIZE} ${SIZE}"><g${dim}>${body}</g></svg>\n`
}

// ico：6 字节头、每张 16 字节目录项，后面接 PNG 原文
function ico(pngs) {
  const head = Buffer.alloc(6 + 16 * pngs.length)
  head.writeUInt16LE(1, 2)
  head.writeUInt16LE(pngs.length, 4)
  let offset = head.length
  pngs.forEach(([size, png], i) => {
    const e = 6 + 16 * i
    head.writeUInt8(size, e)
    head.writeUInt8(size, e + 1)
    head.writeUInt16LE(1, e + 4) // 色面
    head.writeUInt16LE(32, e + 6) // 位深
    head.writeUInt32LE(png.length, e + 8)
    head.writeUInt32LE(offset, e + 12)
    offset += png.length
  })
  return Buffer.concat([head, ...pngs.map(([, png]) => png)])
}

fs.mkdirSync(OUT, { recursive: true })
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'moonsage-icons-'))
try {
  for (const state of ['udp', 'tcp', 'down'])
    for (const kind of ['common', 'sys', 'tun'])
      for (const style of ['mono', 'color']) {
        const name = `tray-${state}-${kind}-${style}`
        const src = path.join(tmp, `${name}.svg`)
        fs.writeFileSync(src, svg(state, kind, style))
        execFileSync(
          'sips',
          ['-s', 'format', 'png', src, '--out', path.join(OUT, `${name}.png`)],
          {
            stdio: 'ignore',
          },
        )
        console.log(path.relative(ROOT, path.join(OUT, `${name}.png`)))
      }
  const icons = path.join(ROOT, 'src-tauri/icons')
  const small = path.join(tmp, 'logo-16.png')
  execFileSync(
    'sips',
    ['-z', '16', '16', path.join(icons, 'icon.png'), '--out', small],
    {
      stdio: 'ignore',
    },
  )
  const logo = path.join(ROOT, 'src/assets/image/logo.ico')
  fs.writeFileSync(
    logo,
    ico([
      [32, fs.readFileSync(path.join(icons, '32x32.png'))],
      [16, fs.readFileSync(small)],
    ]),
  )
  console.log(path.relative(ROOT, logo))
} finally {
  fs.rmSync(tmp, { recursive: true, force: true })
}
