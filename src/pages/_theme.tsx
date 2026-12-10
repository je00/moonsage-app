import getSystem from '@/utils/get-system'
const OS = getSystem()

// default theme setting
// MoonSage：配色取面板的 web/static/moonsage/theme.css（天蓝一套，浅色、深色两种）
export const defaultTheme = {
  primary_color: '#1C7091',
  secondary_color: '#64599A',
  primary_text: '#193444',
  secondary_text: '#586F7D',
  info_color: '#1C7091',
  error_color: '#B63245',
  warning_color: '#B9822F',
  success_color: '#26754E',
  background_color: '#F0F6F8',
  font_family: `-apple-system, BlinkMacSystemFont,"Microsoft YaHei UI", "Microsoft YaHei", Roboto, "Helvetica Neue", Arial, sans-serif, "Apple Color Emoji"${
    OS === 'windows' ? ', twemoji mozilla' : ''
  }`,
}

// dark mode
export const defaultDarkTheme = {
  ...defaultTheme,
  primary_color: '#63BDE7',
  secondary_color: '#C1B2E6',
  primary_text: '#E8F3FA',
  background_color: '#101D27',
  secondary_text: '#A0B8C7',
  info_color: '#63BDE7',
  error_color: '#FF8A91',
  warning_color: '#EAC082',
  success_color: '#74D2A1',
}

// MoonSage：表面色和设备语义色，取面板的 theme.css（--bg、--panel、--line）和 topology.css（三类设备）；
// 不进「主题设置」和 IVergeTheme，由 use-custom-theme 注入成下面这些 CSS 变量
export const surfaceVars = {
  canvas: '--background-color',
  card: '--surface-card',
  item: '--surface-item',
  border: '--window-border-color',
  awg: '--device-awg',
  vless: '--device-vless',
  vps: '--device-vps',
} as const

type SurfaceTokens = Record<keyof typeof surfaceVars, string>

export const surfaceTheme: Record<'light' | 'dark', SurfaceTokens> = {
  light: {
    canvas: '#E6EFF3',
    card: '#FFFFFF',
    item: '#FFFFFF',
    border: '#D7E4E9',
    awg: '#226B93',
    vless: '#64599A',
    vps: '#394F69',
  },
  dark: {
    canvas: '#101D27',
    card: '#182C39',
    item: '#142633',
    border: '#314958',
    awg: '#76C6EF',
    vless: '#C1B2E6',
    vps: '#D8E6F1',
  },
}
