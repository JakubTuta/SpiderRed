import { createFileRoute } from '@tanstack/react-router'

import { ProgramsPage } from '@/features/connections/programs-page'

export const Route = createFileRoute('/programs')({
  component: ProgramsPage,
})
