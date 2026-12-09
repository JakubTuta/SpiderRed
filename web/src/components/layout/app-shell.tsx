import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'

import { TooltipProvider } from '@/components/ui/tooltip'
import { HelperBanner } from '@/features/helper/helper-banner'
import { useSettings } from '@/features/settings/use-settings'

const LINKS = [
  { to: '/', label: 'Overview' },
  { to: '/devices', label: 'Devices' },
  { to: '/activity', label: 'Activity' },
  { to: '/history', label: 'History' },
  { to: '/lookups', label: 'Lookups' },
  { to: '/blocking', label: 'Blocking' },
  { to: '/settings', label: 'Settings' },
  { to: '/help', label: 'Help' },
] as const

/** Page frame: title, main navigation and the content area. */
export function AppShell({ children, live = true }: { children: ReactNode; live?: boolean }) {
  const settings = useSettings()
  // The name lookups page only means something while the home name server is on (ADR-027).
  const links = LINKS.filter(
    (link) => link.to !== '/lookups' || (settings.isSuccess && settings.data.dnsSensor),
  )

  return (
    <TooltipProvider>
      <div className="mx-auto flex min-h-screen max-w-4xl flex-col px-4 pb-8">
        <header className="flex flex-wrap items-center justify-between gap-3 py-4">
          <h1 className="text-xl font-semibold tracking-tight">
            <span className="text-primary">Spider</span>Red
          </h1>
          <nav aria-label="Main">
            <ul className="flex gap-1">
              {links.map((link) => (
                <li key={link.to}>
                  <Link
                    to={link.to}
                    activeOptions={{ exact: link.to === '/' }}
                    className="rounded-md px-3 py-1.5 text-sm font-medium text-muted-foreground hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                    activeProps={{ className: 'bg-accent text-foreground', 'aria-current': 'page' }}
                  >
                    {link.label}
                  </Link>
                </li>
              ))}
            </ul>
          </nav>
        </header>
        <HelperBanner />
        {live ? null : (
          <p
            role="status"
            className="mb-4 rounded-md border bg-muted px-3 py-2 text-sm text-muted-foreground"
          >
            Live updates paused. Reconnecting…
          </p>
        )}
        <main className="flex-1">{children}</main>
      </div>
    </TooltipProvider>
  )
}
