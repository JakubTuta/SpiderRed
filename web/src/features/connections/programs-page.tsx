import { useId, useState } from 'react'

import type { About } from '@/api/generated/About'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { ProgramTraffic } from '@/api/generated/ProgramTraffic'
import type { Rule } from '@/api/generated/Rule'
import { TextLink } from '@/components/kit/button'
import { SearchField } from '@/components/kit/controls'
import { Icon } from '@/components/kit/icon'
import { Chip } from '@/components/kit/labels'
import { Notice, Unavailable } from '@/components/kit/messages'
import { EmptyState, ErrorState, LoadingRows } from '@/components/kit/states'
import { Card, PageColumn, PageHeader } from '@/components/kit/surfaces'
import { RuleButton } from '@/features/blocking/rule-button'
import { isBlockable } from '@/features/blocking/blockable'
import { ruleIsBlocking, ruleStateText } from '@/features/blocking/rule-text'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { AboutPopover } from '@/features/directory/about-popover'
import {
  displayTitle,
  isKnown,
  selfDescription,
  showsOriginalName,
} from '@/features/directory/about-text'
import { categoryInfo } from '@/features/directory/categories'
import { plural } from '@/lib/format'
import { useRateUnit } from '@/lib/use-rate-unit'
import { cn } from '@/lib/utils'

import {
  DEFAULT_PROGRAM_SORT,
  firstDirection,
  groupByProgram,
  matchesSearch,
  type ProgramActivity,
  type ProgramSort,
  type ProgramSortKey,
  sortPrograms,
} from './group-connections'
import { useConnections } from './use-connections'
import { useTraffic } from './use-traffic'

/** Kinds of program that keep Windows and its safety working. SpiderRed will not stop these. */
const KEEPS_WINDOWS_WORKING: readonly string[] = ['windows', 'security', 'updates']

/** Whether a rule about this program is allowed: it has a name and does not keep Windows going. */
function canStop(activity: ProgramActivity): boolean {
  const category = activity.about?.category
  return (
    isBlockable(activity.program) &&
    !(category !== null && category !== undefined && KEEPS_WINDOWS_WORKING.includes(category))
  )
}

/** The line under a program's name: its file name and what kind of program it is. */
function subLine(activity: ProgramActivity): string {
  const kind = activity.about?.category
    ? categoryInfo(activity.about.category).label
    : activity.about
      ? 'Describes itself'
      : 'Not known'
  return `${activity.program} · ${kind}`
}

/** Words for where SpiderRed's words about a program come from. */
function provenance(about: About): string {
  if (isKnown(about)) {
    const maker = about.madeBy ? `Made by ${about.madeBy} · ` : ''
    return `${maker}from SpiderRed's directory of common programs.`
  }
  return selfDescription(about)
}

/** Programs on this PC that are using the network right now, busiest first. */
export function ProgramsPage() {
  const connections = useConnections()
  const traffic = useTraffic()
  const rules = useRules()
  const blocking = useBlocking()
  const speedsKnown = traffic.isSuccess && traffic.data.available
  const speeds = new Map(traffic.data?.items.map((item) => [item.program, item]))
  const [search, setSearch] = useState('')
  const [sort, setSort] = useState<ProgramSort>(DEFAULT_PROGRAM_SORT)
  const programs = sortPrograms(
    groupByProgram(connections.data?.items ?? [], connections.data?.about),
    speeds,
    sort,
  )
  const shown = programs.filter((activity) => matchesSearch(activity, search))
  // The rules of programs, by the name this list shows.
  const ruleOf = new Map<string, Rule>()
  for (const rule of rules.data ?? []) {
    if (rule.subject.kind === 'program') ruleOf.set(rule.subject.program, rule)
  }
  const guessedNames = connections.data?.items.some(
    (connection) => connection.remoteKind === 'website',
  )

  return (
    <PageColumn>
      <PageHeader
        title="Programs on this PC"
        subtitle="Which programs use the network right now. Pick a column title to sort."
      />
      <Notice tone="neutral">
        Programs are known by their file name, like msedge. Another program could use the same name.
        {guessedNames
          ? ' Website names are a guess. SpiderRed learns them from the lookups your programs make, so a name can be wrong or missing.'
          : ''}
      </Notice>
      {traffic.isSuccess && !traffic.data.available ? (
        <Unavailable title="Speeds need the background helper">
          To see how fast each program goes, SpiderRed&apos;s background helper has to be running.
          It is not running right now, so only the connections are shown.
        </Unavailable>
      ) : null}

      {connections.isPending ? <LoadingRows /> : null}
      {connections.isError ? (
        <ErrorState
          message={connections.error.message}
          onRetry={() => void connections.refetch()}
        />
      ) : null}
      {connections.isSuccess && connections.data.items.length === 0 ? (
        <EmptyState title="Nothing is using the network right now">
          Open a web page and it will show up here.
        </EmptyState>
      ) : null}
      {connections.isSuccess && connections.data.items.length > 0 ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <SearchField
              label="Search programs"
              placeholder="Search programs and websites"
              className="w-full max-w-sm"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value)
              }}
            />
            {speedsKnown ? <TotalSpeed speeds={traffic.data.items} /> : null}
          </div>
          {shown.length === 0 ? (
            <EmptyState title={`No program matches “${search.trim()}”`}>
              Try a shorter word, or clear the search.
            </EmptyState>
          ) : (
            <Card className="overflow-hidden">
              <SortHeader
                sort={sort}
                onSort={(key) => {
                  setSort(
                    sort.key === key
                      ? { key, direction: sort.direction === 'asc' ? 'desc' : 'asc' }
                      : { key, direction: firstDirection(key) },
                  )
                }}
              />
              <ul className="divide-y divide-line">
                {shown.map((activity) => (
                  <li key={activity.program}>
                    <ProgramRow
                      activity={activity}
                      speed={speeds.get(activity.program)}
                      speedsKnown={speedsKnown}
                      rule={ruleOf.get(activity.program.toLowerCase())}
                      blocking={blocking.data}
                    />
                  </li>
                ))}
              </ul>
            </Card>
          )}
          <p className="text-sm text-muted-foreground">
            &ldquo;Lines&rdquo; are open connections to other computers. Speeds update every few
            seconds.
          </p>
        </>
      ) : null}
    </PageColumn>
  )
}

const SORT_COLUMNS: { key: ProgramSortKey; label: string; right: boolean }[] = [
  { key: 'program', label: 'Program', right: false },
  { key: 'download', label: 'Download', right: true },
  { key: 'upload', label: 'Upload', right: true },
  { key: 'lines', label: 'Lines', right: true },
]

/** Words that say which way a column runs, for people who cannot see the arrow. */
function directionWords(key: ProgramSortKey, direction: ProgramSort['direction']): string {
  if (key === 'program') return direction === 'asc' ? 'A to Z' : 'Z to A'
  return direction === 'asc' ? 'lowest first' : 'highest first'
}

/** The column titles of the list. Each one sorts the list; pressing it again turns the order round. */
function SortHeader({
  sort,
  onSort,
}: {
  sort: ProgramSort
  onSort: (key: ProgramSortKey) => void
}) {
  return (
    <div
      role="group"
      aria-label="Sort programs by"
      className="hidden grid-cols-[minmax(0,1fr)_96px_96px_60px_24px] gap-x-3 border-b border-line px-[22px] py-1.5 text-[13px] font-medium text-muted-foreground sm:grid"
    >
      {SORT_COLUMNS.map(({ key, label, right }) => {
        const active = sort.key === key
        return (
          <button
            key={key}
            type="button"
            aria-pressed={active}
            aria-label={active ? `${label}, sorted ${directionWords(key, sort.direction)}` : label}
            onClick={() => {
              onSort(key)
            }}
            className={cn(
              '-mx-1 flex items-center gap-1 rounded-md px-1 py-1.5 hover:text-foreground',
              right ? 'justify-end' : 'justify-start',
              active && 'text-foreground',
            )}
          >
            {label}
            {active ? <Icon name={sort.direction === 'asc' ? 'chevU' : 'chevD'} size={14} /> : null}
          </button>
        )
      })}
      <span />
    </div>
  )
}

function ProgramRow({
  activity,
  speed,
  speedsKnown,
  rule,
  blocking,
}: {
  activity: ProgramActivity
  speed: ProgramTraffic | undefined
  speedsKnown: boolean
  rule: Rule | undefined
  blocking: BlockingStatus | undefined
}) {
  const [open, setOpen] = useState(false)
  const { rate } = useRateUnit()
  const detailsId = useId()
  const title = displayTitle(activity.program, activity.about)
  const down = speedsKnown ? rate(speed?.downloadBytesPerSec ?? 0) : '—'
  const up = speedsKnown ? rate(speed?.uploadBytesPerSec ?? 0) : '—'
  const speech = speedsKnown ? `, downloading ${down}, uploading ${up}` : ''

  return (
    <div className={cn(open && 'bg-surface')}>
      <h3 className="m-0 text-base font-normal">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={detailsId}
          aria-label={`${title}${speech}, ${plural(activity.connectionCount, 'line')}`}
          onClick={() => {
            setOpen(!open)
          }}
          className="grid w-full grid-cols-[minmax(0,1fr)_auto_24px] items-center gap-x-3 px-[22px] py-3.5 text-left hover:bg-hover sm:grid-cols-[minmax(0,1fr)_96px_96px_60px_24px]"
        >
          <span className="flex min-w-0 items-center gap-3.5">
            <LetterTile name={title} />
            <span className="min-w-0">
              <span className="block truncate font-semibold">{title}</span>
              <span className="block truncate text-[13px] text-muted-foreground">
                {subLine(activity)}
              </span>
            </span>
          </span>
          <span className="text-right font-semibold tabular-nums">{down}</span>
          <span className="hidden text-right text-text2 tabular-nums sm:block">{up}</span>
          <span className="hidden text-right text-text2 tabular-nums sm:block">
            {activity.connectionCount}
          </span>
          <Icon
            name={open ? 'chevU' : 'chevD'}
            size={18}
            className="justify-self-end text-muted-foreground"
          />
        </button>
      </h3>
      <div id={detailsId} hidden={!open}>
        {open ? <Details activity={activity} rule={rule} blocking={blocking} /> : null}
      </div>
    </div>
  )
}

function Details({
  activity,
  rule,
  blocking,
}: {
  activity: ProgramActivity
  rule: Rule | undefined
  blocking: BlockingStatus | undefined
}) {
  const title = displayTitle(activity.program, activity.about)
  const about = activity.about
  return (
    <div className="grid gap-x-10 gap-y-6 px-[22px] pt-1 pb-6 md:grid-cols-2 md:pl-[76px]">
      <section aria-label={`What is ${title}?`} className="flex flex-col gap-2.5">
        <h4 className="text-sm font-semibold text-muted-foreground">What is this?</h4>
        {about ? (
          <>
            <p className="flex flex-wrap items-center gap-2.5 text-lg font-semibold">
              {title}
              {about.category ? <Chip>{categoryInfo(about.category).label}</Chip> : null}
            </p>
            {showsOriginalName(activity.program, about) ? (
              <p className="text-sm text-muted-foreground">File name: {activity.program}</p>
            ) : null}
            {about.explanation ? (
              <p className="leading-relaxed text-text2">{about.explanation}</p>
            ) : null}
            <p className="text-sm text-muted-foreground">{provenance(about)}</p>
          </>
        ) : (
          <p className="leading-relaxed text-text2">
            SpiderRed does not know this program. It knows only its file name, &ldquo;
            {activity.program}&rdquo;. Another program could use the same name.
          </p>
        )}
      </section>
      <section aria-label={`Who ${title} talks to`} className="flex flex-col gap-3">
        <h4 className="text-sm font-semibold text-muted-foreground">Who it talks to</h4>
        <ul className="flex flex-col gap-2.5">
          {activity.peers.map((peer) => (
            <li key={`${peer.kind}:${peer.name}`}>
              <p className="flex items-center gap-1.5 font-semibold break-all">
                {peer.name}
                {peer.about ? (
                  <AboutPopover name={peer.name} about={peer.about} kind="website" />
                ) : null}
              </p>
              <p className="text-[13px] break-all text-muted-foreground">
                {peer.example.address} : {peer.example.port}
                {peer.example.service ? ` · ${peer.example.service}` : ''}
                {peer.count > 1 ? ` · ${plural(peer.count, 'line')}` : ''}
              </p>
            </li>
          ))}
        </ul>
        <StopIt activity={activity} title={title} rule={rule} blocking={blocking} />
      </section>
    </div>
  )
}

function StopIt({
  activity,
  title,
  rule,
  blocking,
}: {
  activity: ProgramActivity
  title: string
  rule: Rule | undefined
  blocking: BlockingStatus | undefined
}) {
  if (rule) {
    return (
      <p className="flex flex-wrap items-center gap-3">
        <Chip
          tone={ruleIsBlocking(rule, blocking) ? 'warn' : 'neutral'}
          icon={ruleIsBlocking(rule, blocking) ? 'ban' : undefined}
        >
          {ruleStateText(rule, blocking)}
        </Chip>
        <TextLink to="/blocking" aria-label={`Edit the rule for ${title}`}>
          Edit its rule
        </TextLink>
      </p>
    )
  }
  if (!canStop(activity)) {
    return (
      <p className="flex items-start gap-2 text-sm text-muted-foreground">
        <Icon name="lock" size={16} className="mt-0.5" />
        {isBlockable(activity.program)
          ? 'This program keeps Windows or your security working, so SpiderRed will not stop it.'
          : 'SpiderRed cannot tell which program this is, so it cannot stop it.'}
      </p>
    )
  }
  return (
    <div>
      <RuleButton
        preset={{ kind: 'program', program: activity.program, title }}
        label="Block…"
        ariaLabel={`Block ${title}`}
      />
    </div>
  )
}

/** The first letter of a program in a rounded square. */
function LetterTile({ name }: { name: string }) {
  return (
    <span
      aria-hidden="true"
      className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-brand-tint text-[15px] font-bold text-brand-text"
    >
      {name.charAt(0).toUpperCase()}
    </span>
  )
}

/** Everything this PC moves right now. */
function TotalSpeed({ speeds }: { speeds: ProgramTraffic[] }) {
  const { rate } = useRateUnit()
  const download = speeds.reduce((total, item) => total + item.downloadBytesPerSec, 0)
  const upload = speeds.reduce((total, item) => total + item.uploadBytesPerSec, 0)
  return (
    <p className="text-sm text-text2">
      This PC now: downloading {rate(download)}, uploading {rate(upload)}.
    </p>
  )
}
