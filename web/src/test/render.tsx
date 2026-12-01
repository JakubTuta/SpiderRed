import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { createMemoryHistory, createRouter, RouterProvider } from '@tanstack/react-router'
import { render, type RenderResult } from '@testing-library/react'
import type { ReactElement } from 'react'

import { TooltipProvider } from '@/components/ui/tooltip'
import { routeTree } from '@/routeTree.gen'

/** A client that never retries, so failures show up immediately in tests. */
export function createTestClient(): QueryClient {
  return new QueryClient({ defaultOptions: { queries: { retry: false } } })
}

/** Renders a component with everything the real app provides, except the router. */
export function renderWithProviders(ui: ReactElement): RenderResult & { client: QueryClient } {
  const client = createTestClient()
  const result = render(
    <QueryClientProvider client={client}>
      <TooltipProvider>{ui}</TooltipProvider>
    </QueryClientProvider>,
  )
  return { ...result, client }
}

/** Renders the whole app at `path`. */
export async function renderApp(path: string): Promise<RenderResult & { client: QueryClient }> {
  const client = createTestClient()
  const router = createRouter({
    routeTree,
    history: createMemoryHistory({ initialEntries: [path] }),
  })
  await router.load()
  const result = render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  )
  return { ...result, client }
}
