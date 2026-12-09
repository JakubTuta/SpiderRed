import { createRouter, type RouterHistory } from '@tanstack/react-router'

import { RouteError } from '@/components/layout/route-errors'

import { routeTree } from './routeTree.gen'

/**
 * The app's router. A page that crashes shows `RouteError` inside the page frame, so the menu
 * stays. The tests build their router here too, so they see what a person sees.
 */
export function createAppRouter(history?: RouterHistory) {
  return createRouter({
    routeTree,
    history,
    defaultPreload: 'intent',
    defaultErrorComponent: RouteError,
  })
}

declare module '@tanstack/react-router' {
  interface Register {
    router: ReturnType<typeof createAppRouter>
  }
}
