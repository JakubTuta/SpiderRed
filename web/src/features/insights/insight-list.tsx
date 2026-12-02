import { Link } from '@tanstack/react-router'
import { Lightbulb, Newspaper } from 'lucide-react'
import { useId } from 'react'

import type { Insight } from '@/api/generated/Insight'
import type { InsightPage } from '@/api/generated/InsightPage'
import type { InsightTone } from '@/api/generated/InsightTone'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'

/** Where each page an insight can point to lives. A new page in Rust fails the build here. */
const PAGE_PATHS = {
  devices: '/devices',
  activity: '/activity',
  history: '/history',
  settings: '/settings',
  help: '/help',
} as const satisfies Record<InsightPage, string>

/** What the label says, so the tone is never only a color or an icon. */
const TONES = {
  news: { label: 'News', Icon: Newspaper },
  tip: { label: 'Tip', Icon: Lightbulb },
} as const satisfies Record<InsightTone, { label: string; Icon: typeof Newspaper }>

/** The things on the network that are worth a look this week. */
export function InsightList({ items }: { items: Insight[] }) {
  const headingId = useId()
  return (
    <section aria-labelledby={headingId} className="space-y-3">
      <h3 id={headingId} className="text-lg font-semibold">
        Worth a look
      </h3>
      {items.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nothing needs your attention right now.</p>
      ) : (
        <ul className="space-y-3">
          {items.map((item) => (
            <li key={item.kind}>
              <InsightCard item={item} />
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function InsightCard({ item }: { item: Insight }) {
  const { label, Icon } = TONES[item.tone]
  return (
    <Card>
      <CardContent className="space-y-2">
        <div className="flex items-center gap-2">
          <Badge variant="secondary">
            <Icon aria-hidden="true" />
            {label}
          </Badge>
          <h4 className="font-medium">{item.title}</h4>
        </div>
        <p className="text-sm">{item.body}</p>
        {item.action ? (
          <Link
            to={PAGE_PATHS[item.action.page]}
            className="inline-block text-sm font-medium underline underline-offset-4"
          >
            {item.action.label}
          </Link>
        ) : null}
      </CardContent>
    </Card>
  )
}
