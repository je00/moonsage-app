// SPDX-License-Identifier: GPL-3.0-only
// MoonSage 新加，2026-12。设置页同款无框大圆角卡片，底色读主题的卡片表面色（_theme.tsx 的 surfaceTheme），
// 给「设备」页、「首次运行引导」页用。
import { Box, type BoxProps } from '@mui/material'

export function SurfaceCard({ sx, ...props }: BoxProps) {
  return (
    <Box
      {...props}
      sx={[
        // 内边距算在宽度里：「设备」页详情栏定宽 260，带上 p 不能变宽
        {
          borderRadius: 2,
          backgroundColor: 'var(--surface-card)',
          boxSizing: 'border-box',
        },
        ...(Array.isArray(sx) ? sx : [sx]),
      ]}
    />
  )
}
