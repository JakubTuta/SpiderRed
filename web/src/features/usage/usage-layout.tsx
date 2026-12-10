import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'

const TABS = [
  { to: '/usage', label: 'Now' },
  { to: '/usage/past', label: 'Past' },
] as const

/** The Usage page: what is using the network now, and what it used in the past. */
export function UsageLayout({ children }: { children: ReactNode }) {
  return (
    <section aria-labelledby="usage-heading" className="space-y-4">
      <div className="space-y-3">
        <h2 id="usage-heading" className="text-2xl font-semibold tracking-tight">
          Usage
        </h2>
        <nav aria-label="Usage views">
          <ul className="flex gap-1">
            {TABS.map((tab) => (
              <li key={tab.to}>
                <Link
                  to={tab.to}
                  activeOptions={{ exact: true }}
                  className="rounded-md px-3 py-1.5 text-sm font-medium text-muted-foreground hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                  activeProps={{ className: 'bg-accent text-foreground', 'aria-current': 'page' }}
                >
                  {tab.label}
                </Link>
              </li>
            ))}
          </ul>
        </nav>
      </div>
      {children}
    </section>
  )
}
