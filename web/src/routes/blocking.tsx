import { createFileRoute } from '@tanstack/react-router'

import { BlockingPage } from '@/features/blocking/blocking-page'

export const Route = createFileRoute('/blocking')({
  component: BlockingPage,
})
