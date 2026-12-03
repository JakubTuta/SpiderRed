import { createFileRoute } from '@tanstack/react-router'

import { LookupsPage } from '@/features/lookups/lookups-page'

export const Route = createFileRoute('/lookups')({
  component: LookupsPage,
})
