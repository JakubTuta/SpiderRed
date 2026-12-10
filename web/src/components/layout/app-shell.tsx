import { Link } from '@tanstack/react-router'
import {
  ChartColumn,
  CircleQuestionMark,
  House,
  Laptop,
  Radio,
  Settings,
  ShieldCheck,
} from 'lucide-react'
import type { ReactNode } from 'react'

import { TooltipProvider } from '@/components/ui/tooltip'
import { HelperBanner } from '@/features/helper/helper-banner'

const LINKS = [
  { to: '/', label: 'Home', icon: House },
  { to: '/devices', label: 'Devices', icon: Laptop },
  { to: '/usage', label: 'Usage', icon: ChartColumn },
  { to: '/live', label: 'Live', icon: Radio },
  { to: '/protection', label: 'Protection', icon: ShieldCheck },
  { to: '/settings', label: 'Settings', icon: Settings },
  { to: '/help', label: 'Help', icon: CircleQuestionMark },
] as const

/** Page frame: the main menu on the side and the content next to it. */
export function AppShell({ children, live = true }: { children: ReactNode; live?: boolean }) {
  return (
    <TooltipProvider>
      <div className="mx-auto flex min-h-screen max-w-6xl flex-col gap-2 px-4 md:flex-row md:gap-8">
        <div className="shrink-0 py-4 md:w-44">
          <h1 className="px-3 pb-3 text-xl font-semibold tracking-tight md:pb-6">
            <span className="text-primary">Spider</span>Red
          </h1>
          <nav aria-label="Main" className="md:sticky md:top-4">
            <ul className="flex flex-wrap gap-1 md:flex-col">
              {LINKS.map((link) => (
                <li key={link.to}>
                  <Link
                    to={link.to}
                    activeOptions={{ exact: link.to === '/' }}
                    className="flex items-center gap-2 rounded-md px-3 py-1.5 text-sm font-medium text-muted-foreground hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                    activeProps={{ className: 'bg-accent text-foreground', 'aria-current': 'page' }}
                  >
                    <link.icon aria-hidden="true" className="size-4 shrink-0" />
                    {link.label}
                  </Link>
                </li>
              ))}
            </ul>
          </nav>
        </div>
        <div className="min-w-0 flex-1 pb-8 md:py-4">
          <HelperBanner />
          {live ? null : (
            <p
              role="status"
              className="mb-4 rounded-md border bg-muted px-3 py-2 text-sm text-muted-foreground"
            >
              Live updates paused. Reconnecting…
            </p>
          )}
          <main>{children}</main>
        </div>
      </div>
    </TooltipProvider>
  )
}
