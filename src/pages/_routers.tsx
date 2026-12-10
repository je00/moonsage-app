import { createBrowserRouter, RouteObject } from 'react-router'

import Layout from './_layout'
import { navItems } from './_navigation'
import EnrollPage from './enroll'

export const router = createBrowserRouter([
  {
    path: '/',
    Component: Layout,
    children: [
      ...navItems.map(
        (item) =>
          ({
            path: item.path,
            Component: item.Component,
          }) as RouteObject,
      ),
      // MoonSage：首次运行向导，不进侧栏（Z8e 方案）
      { path: '/enroll', Component: EnrollPage },
    ],
  },
])
