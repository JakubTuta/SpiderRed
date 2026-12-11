import { createFileRoute } from '@tanstack/react-router'

import { SpeedPage } from '@/features/speed/speed-page'

export const Route = createFileRoute('/speed')({
  component: SpeedPage,
})
