import { Link } from '@tanstack/react-router'
import { Pause, Play } from 'lucide-react'
import { useState } from 'react'

import type { ConnectionAbout } from '@/api/generated/ConnectionAbout'
import type { FeedEntry } from '@/api/generated/FeedEntry'
import type { FeedList } from '@/api/generated/FeedList'
import { EmptyState, ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { AboutPopover } from '@/features/directory/about-popover'
import { formatClock } from '@/lib/format'

import {
  detailsOf,
  type FeedFilter,
  FILTERS,
  filterFeed,
  isFeedFilter,
  KIND_WORDS,
  linesSince,
} from './feed-text'
import { useFeed } from './use-feed'

/** What is happening on the network, line by line, as it happens. Nothing here is saved. */
export function FeedPage() {
  const feed = useFeed()
  const [show, setShow] = useState<FeedFilter>('all')
  const [search, setSearch] = useState('')
  // The page as it was when it was paused. `null` while it follows the feed.
  const [paused, setPaused] = useState<FeedList | null>(null)
  const shownList = paused ?? feed.data

  return (
    <section aria-labelledby="live-heading" className="space-y-4">
      <div className="space-y-1">
        <h2 id="live-heading" className="text-2xl font-semibold tracking-tight">
          Live
        </h2>
        <p className="text-sm text-muted-foreground">
          What is happening on your network, as it happens. SpiderRed keeps only the latest lines,
          in memory. Nothing is saved, and it is all gone when SpiderRed restarts.
        </p>
        <p className="text-sm text-muted-foreground">
          Websites that other devices look up show here when the home name server is on. You can
          switch it on under{' '}
          <Link to="/protection" className="font-medium underline underline-offset-4">
            Protection
          </Link>
          .
        </p>
      </div>

      {feed.isPending ? <LoadingRows /> : null}
      {feed.isError ? (
        <ErrorState message={feed.error.message} onRetry={() => void feed.refetch()} />
      ) : null}
      {feed.isSuccess && shownList ? (
        <>
          <div className="flex flex-wrap items-center gap-3">
            <Input
              type="search"
              aria-label="Search the live feed"
              placeholder="Search programs, websites and addresses"
              className="max-w-xs"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value)
              }}
            />
            <ToggleGroup
              type="single"
              variant="outline"
              size="sm"
              value={show}
              aria-label="Show"
              onValueChange={(value) => {
                // Clicking the choice that is already picked sends an empty value. Keep the choice.
                if (isFeedFilter(value)) setShow(value)
              }}
            >
              {FILTERS.map((filter) => (
                <ToggleGroupItem key={filter.value} value={filter.value}>
                  {filter.label}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                setPaused(paused ? null : feed.data)
              }}
            >
              {paused ? <Play aria-hidden="true" /> : <Pause aria-hidden="true" />}
              {paused ? 'Resume' : 'Pause'}
            </Button>
          </div>
          {paused ? (
            <p role="status" className="text-sm text-muted-foreground">
              {pausedText(linesSince(paused.latestId, feed.data.latestId))}
            </p>
          ) : null}
          <Lines list={shownList} show={show} search={search} />
        </>
      ) : null}
    </section>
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
        Try a shorter word, or choose Everything to see all lines.
      </EmptyState>
    )
  }
  return (
    <ul aria-label="Lines of the live feed" className="divide-y rounded-lg border">
      {shown.map((entry) => (
        <li key={entry.id}>
          <Line entry={entry} about={list.about} />
        </li>
      ))}
    </ul>
  )
}

function Line({ entry, about }: { entry: FeedEntry; about: ConnectionAbout }) {
  const program = entry.program === null ? undefined : about.programs[entry.program]
  const website = entry.website === null ? undefined : about.websites[entry.website]
  const details = detailsOf(entry)
  return (
    <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1 px-3 py-2 text-sm">
      <time dateTime={entry.at} className="w-16 shrink-0 text-muted-foreground tabular-nums">
        {formatClock(entry.at)}
      </time>
      <Badge variant={entry.kind === 'blocked' ? 'default' : 'outline'} className="w-24 shrink-0">
        {KIND_WORDS[entry.kind]}
      </Badge>
      <span className="min-w-0 flex-1 break-words">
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
      </span>
      {details.length > 0 ? (
        <details className="w-full pl-[7.5rem] text-muted-foreground">
          <summary className="w-fit cursor-pointer rounded-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">
            Details
          </summary>
          <dl className="mt-1 grid grid-cols-[auto_1fr] gap-x-3">
            {details.map((detail) => (
              <div key={detail.label} className="contents">
                <dt>{detail.label}</dt>
                <dd className="break-all text-foreground">{detail.value}</dd>
              </div>
            ))}
          </dl>
        </details>
      ) : null}
    </div>
  )
}
