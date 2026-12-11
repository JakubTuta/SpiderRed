import { Link } from '@tanstack/react-router'

import type { Insight } from '@/api/generated/Insight'
import type { InsightPage } from '@/api/generated/InsightPage'
import type { InsightTone } from '@/api/generated/InsightTone'
import { linkStyles } from '@/components/kit/button'
import { Chip, type ChipTone } from '@/components/kit/labels'
import { Card } from '@/components/kit/surfaces'

/** Where each page an insight can point to lives. A new page in Rust fails the build here. */
const PAGE_PATHS = {
  devices: '/devices',
  usagePast: '/past',
  help: '/learn',
} as const satisfies Record<InsightPage, string>

/** What the label says, so the tone is never only a colour. */
const TONES = {
  news: { label: 'News', tone: 'news' },
  tip: { label: 'Tip', tone: 'brand' },
} as const satisfies Record<InsightTone, { label: string; tone: ChipTone }>

/** The things on the network that are worth a look this week. */
export function InsightList({ items }: { items: Insight[] }) {
  if (items.length === 0) {
    return (
      <Card className="px-6 py-5 text-muted-foreground">
        Nothing needs your attention right now.
      </Card>
    )
  }
  return (
    <Card className="overflow-hidden">
      <ul className="divide-y divide-line">
        {items.map((item) => (
          <InsightRow key={item.kind} item={item} />
        ))}
      </ul>
    </Card>
  )
}

function InsightRow({ item }: { item: Insight }) {
  const { label, tone } = TONES[item.tone]
  return (
    <li className="flex flex-wrap items-center gap-4 px-6 py-[18px]">
      <Chip tone={tone} className="w-11 justify-center">
        {label}
      </Chip>
      <div className="flex min-w-[240px] flex-1 flex-col gap-0.5">
        <h3 className="font-semibold">{item.title}</h3>
        <p className="text-sm text-muted-foreground">{item.body}</p>
      </div>
      {item.action ? (
        <Link to={PAGE_PATHS[item.action.page]} className={linkStyles}>
          {item.action.label}
        </Link>
      ) : null}
    </li>
  )
}
