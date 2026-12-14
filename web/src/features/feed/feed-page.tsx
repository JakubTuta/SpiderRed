import { useState } from 'react'

import type { ConnectionAbout } from '@/api/generated/ConnectionAbout'
import type { FeedEntry } from '@/api/generated/FeedEntry'
import type { FeedKind } from '@/api/generated/FeedKind'
import type { FeedList } from '@/api/generated/FeedList'
import type { OpenConnectionList } from '@/api/generated/OpenConnectionList'
import { Button, TextLink } from '@/components/kit/button'
import { Segmented, SearchField } from '@/components/kit/controls'
import type { IconName } from '@/components/kit/icon'
import { Chip, type ChipTone } from '@/components/kit/labels'
import { Notice } from '@/components/kit/messages'
import { EmptyState, ErrorState, LoadingRows } from '@/components/kit/states'
import { Card, PageColumn, PageHeader, SectionHeader } from '@/components/kit/surfaces'
import { AboutPopover } from '@/features/directory/about-popover'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { formatClock } from '@/lib/format'

import {
  detailLine,
  type FeedFilter,
  FILTERS,
  filterFeed,
  KIND_WORDS,
  linesSince,
} from './feed-text'
import { OpenConnections } from './open-connections'
import { useFeed } from './use-feed'
import { useOpenConnections } from './use-open-connections'

/** How each kind of line looks. The word is always there, so colour is never the only signal. */
const KIND_LOOK: Record<FeedKind, { tone: ChipTone; icon: IconName }> = {
  lookup: { tone: 'brand', icon: 'globe' },
  blocked: { tone: 'warn', icon: 'ban' },
  data: { tone: 'news', icon: 'data' },
  connection: { tone: 'neutral', icon: 'link' },
  device: { tone: 'good', icon: 'devices' },
}

/** What is happening on the network, line by line, as it happens. Nothing here is saved. */
export function FeedPage() {
  const feed = useFeed()
  const open = useOpenConnections()
  const sensor = useLookupSensor()
  const [show, setShow] = useState<FeedFilter>('all')
  const [search, setSearch] = useState('')
  // The page as it was when it was paused. `null` while it follows the feed.
  const [paused, setPaused] = useState<FeedList | null>(null)
  // The open connections as they were then, so what is being read does not move.
  const [pausedOpen, setPausedOpen] = useState<OpenConnectionList | null>(null)
  const shownList = paused ?? feed.data
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'

  return (
    <PageColumn>
      <PageHeader
        title="Live feed"
        subtitle="What is connected now, and what is happening, line by line. Kept in memory only."
      >
        {feed.isSuccess ? (
          <Button
            icon={paused ? 'play' : 'pause'}
            onClick={() => {
              setPaused(paused ? null : feed.data)
              setPausedOpen(paused ? null : (open.data ?? null))
            }}
          >
            {paused ? 'Resume' : 'Pause'}
          </Button>
        ) : null}
      </PageHeader>

      <OpenConnections result={open} frozen={pausedOpen} />

      {feed.isPending ? <LoadingRows /> : null}
      {feed.isError ? (
        <ErrorState message={feed.error.message} onRetry={() => void feed.refetch()} />
      ) : null}
      {feed.isSuccess && shownList ? (
        <>
          <SectionHeader title="What happened" hint="Line by line, newest first." />
          <div className="flex flex-wrap items-center gap-3">
            <Segmented
              label="Show"
              value={show}
              onChange={setShow}
              options={FILTERS.map((filter) => ({ value: filter.value, label: filter.label }))}
            />
            <SearchField
              label="Search the live feed"
              placeholder="Program, website or device"
              className="min-w-[220px] flex-1"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value)
              }}
            />
          </div>
          {paused ? (
            <Notice tone="neutral" icon="pause" role="status">
              {pausedText(linesSince(paused.latestId, feed.data.latestId))}
            </Notice>
          ) : null}
          <Lines list={shownList} show={show} search={search} />
          <p className="text-sm text-muted-foreground">
            Shows the newest 2,000 lines. Nothing is saved: it is all gone when SpiderRed restarts.{' '}
            {nameServerOff ? (
              <>
                Lines about other devices need the home name server, which is off. You can switch it
                on under <TextLink to="/blocking">Blocking</TextLink>.
              </>
            ) : sensor.isSuccess ? (
              'Lines about other devices come from the home name server, which is running.'
            ) : null}
          </p>
        </>
      ) : null}
    </PageColumn>
  )
}

function pausedText(newLines: number): string {
  if (newLines === 0) return 'Paused. Nothing new has happened since.'
  return `Paused. ${newLines === 1 ? '1 new line is' : `${newLines} new lines are`} waiting.`
}

function Lines({ list, show, search }: { list: FeedList; show: FeedFilter; search: string }) {
  if (list.items.length === 0) {
    return (
      <EmptyState title="Nothing has happened yet">
        Open a web page and a line will show up here.
      </EmptyState>
    )
  }
  const shown = filterFeed(list.items, { show, search })
  if (shown.length === 0) {
    return (
      <EmptyState title="No line matches">
        Try a shorter word, or choose All to see every line.
      </EmptyState>
    )
  }
  return (
    <Card className="overflow-hidden">
      <ul aria-label="Lines of the live feed" className="divide-y divide-line">
        {shown.map((entry) => (
          <li key={entry.id}>
            <Line entry={entry} about={list.about} />
          </li>
        ))}
      </ul>
    </Card>
  )
}

function Line({ entry, about }: { entry: FeedEntry; about: ConnectionAbout }) {
  const program = entry.program === null ? undefined : about.programs[entry.program]
  const website = entry.website === null ? undefined : about.websites[entry.website]
  const detail = detailLine(entry)
  const look = KIND_LOOK[entry.kind]
  return (
    <div className="grid grid-cols-[auto_minmax(0,1fr)] items-baseline gap-x-4 gap-y-1.5 px-[22px] py-3 sm:grid-cols-[70px_112px_minmax(0,1fr)]">
      <time dateTime={entry.at} className="text-sm text-muted-foreground tabular-nums">
        {formatClock(entry.at)}
      </time>
      <span>
        <Chip tone={look.tone} icon={look.icon}>
          {KIND_WORDS[entry.kind]}
        </Chip>
      </span>
      <div className="col-span-2 min-w-0 sm:col-span-1">
        <p className="break-words">
          {entry.text}
          {program && entry.program !== null ? (
            <>
              {' '}
              <AboutPopover name={entry.program} about={program} kind="program" />
            </>
          ) : null}
          {website && entry.website !== null ? (
            <>
              {' '}
              <AboutPopover name={entry.website} about={website} kind="website" />
            </>
          ) : null}
        </p>
        {detail === null ? null : (
          <p className="mt-0.5 text-[13px] break-all text-muted-foreground">{detail}</p>
        )}
      </div>
    </div>
  )
}
