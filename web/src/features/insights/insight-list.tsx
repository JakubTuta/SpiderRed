import { Link } from '@tanstack/react-router'

import type { Insight } from '@/api/generated/Insight'
import type { InsightPage } from '@/api/generated/InsightPage'
import type { InsightTone } from '@/api/generated/InsightTone'
import { linkStyles } from '@/components/kit/button'
import { Chip, type ChipTone } from '@/components/kit/labels'
import { Card } from '@/components/kit/surfaces'
import { cn } from '@/lib/utils'

/** Where each page an insight can point to lives. A new page in Rust fails the build here. */
const PAGE_PATHS = {
  devices: '/devices',
  usagePast: '/past',
  help: '/learn',
} as const satisfies Record<InsightPage, string>

/** What the label says, so the tone is never only a colour. */
const TONES = {
  news: { label: 'News', tone: 'news' },
  tip: { label: 'Tip', tone: 'good' },
} as const satisfies Record<InsightTone, { label: string; tone: ChipTone }>

/**
 * The things on the network that are worth a look this week. `bare` leaves out the card, for a
 * list that already sits inside one.
 */
export function InsightList({ items, bare }: { items: Insight[]; bare?: boolean }) {
  if (items.length === 0) {
    return bare ? (
      <p className="text-muted-foreground">Nothing needs your attention right now.</p>
    ) : (
      <Card className="px-6 py-5 text-muted-foreground">
        Nothing needs your attention right now.
      </Card>
    )
  }
  const list = (
    <ul className="divide-y divide-line">
      {items.map((item) => (
        <InsightRow key={item.kind} item={item} bare={bare} />
      ))}
    </ul>
  )
  return bare ? list : <Card className="overflow-hidden">{list}</Card>
}

function InsightRow({ item, bare }: { item: Insight; bare?: boolean }) {
  const { label, tone } = TONES[item.tone]
  return (
    <li className={cn('flex flex-wrap items-center gap-4 py-[18px]', !bare && 'px-6')}>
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
