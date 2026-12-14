import type { UseQueryResult } from '@tanstack/react-query'
import { useState } from 'react'

import type { OpenConnection } from '@/api/generated/OpenConnection'
import type { OpenConnectionList } from '@/api/generated/OpenConnectionList'
import { Button, TextLink } from '@/components/kit/button'
import { SearchField } from '@/components/kit/controls'
import { HelpTip } from '@/components/kit/help-tip'
import { Icon } from '@/components/kit/icon'
import { Notice } from '@/components/kit/messages'
import { EmptyState, Query } from '@/components/kit/states'
import { Card, SectionHeader } from '@/components/kit/surfaces'
import { AboutPopover } from '@/features/directory/about-popover'
import { formatBytes } from '@/lib/format'
import { useNow } from '@/lib/use-now'

import {
  dataWords,
  filterOpen,
  openedText,
  openForText,
  placeDetail,
  placeName,
  programsWithoutNames,
} from './open-text'

/** How many rows show before the person asks for all of them. */
const SHOWN_AT_FIRST = 12

/**
 * What is connected right now: one row for each program and place, with when it opened, how long
 * it has been open and what it moved. `frozen` is the list from the moment the page was paused.
 */
export function OpenConnections({
  result,
  frozen,
}: {
  result: UseQueryResult<OpenConnectionList>
  frozen: OpenConnectionList | null
}) {
  return (
    <section aria-label="Open now" className="flex flex-col gap-3">
      <SectionHeader
        title={
          <span className="flex items-center gap-1.5">
            Open now
            <HelpTip label="What is shown here?">
              One row for each program and place it is connected to. SpiderRed counts the time from
              the moment it first saw the connection, and the data that moved after that. A
              connection that was already open when SpiderRed started says &quot;Before&quot; and
              &quot;At least&quot;, because it opened earlier. Only connections made with TCP are
              listed. Some video and Google traffic uses another way (QUIC) and does not show here,
              but it still counts in the speed.
            </HelpTip>
          </span>
        }
        hint="The connections that are open at this moment. This list updates by itself."
      />
      <Query result={result}>
        {(list) => <Rows list={frozen ?? list} paused={frozen !== null} />}
      </Query>
    </section>
  )
}

function Rows({ list, paused }: { list: OpenConnectionList; paused: boolean }) {
  const now = useNow(5000)
  const [all, setAll] = useState(false)
  const [search, setSearch] = useState('')
  if (list.items.length === 0) {
    return (
      <EmptyState title="Nothing is connected right now">
        When a program opens a connection, it shows up here.
      </EmptyState>
    )
  }
  const matching = filterOpen(list.items, search)
  if (matching.length === 0) {
    return <EmptyState title="No open connection matches">Try a shorter word.</EmptyState>
  }
  const shown = all ? matching : matching.slice(0, SHOWN_AT_FIRST)
  const hiding = programsWithoutNames(list.items)

  return (
    <>
      <SearchField
        label="Search open connections"
        placeholder="Program, website or address"
        className="max-w-[360px]"
        value={search}
        onChange={(event) => {
          setSearch(event.target.value)
        }}
      />
      {hiding.length > 0 ? <NoNames programs={hiding} /> : null}
      <Card className="overflow-x-auto">
        <table className="w-full min-w-[720px] border-collapse text-left">
          <caption className="sr-only">
            {paused ? 'Connections that were open when the page was paused' : 'Open connections'}
          </caption>
          <thead>
            <tr className="border-b border-line text-[13px] text-muted-foreground">
              <th scope="col" className="px-[22px] py-2.5 font-medium">
                Program
              </th>
              <th scope="col" className="px-3 py-2.5 font-medium">
                Connected to
              </th>
              <th scope="col" className="px-3 py-2.5 font-medium">
                Opened
              </th>
              <th scope="col" className="px-3 py-2.5 font-medium">
                Open for
              </th>
              <th scope="col" className="px-[22px] py-2.5 font-medium">
                {list.usageMeasured ? 'Data since then' : 'Data'}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line">
            {shown.map((row) => (
              <Row key={`${row.program}|${row.address}`} row={row} list={list} now={now} />
            ))}
          </tbody>
        </table>
      </Card>
      <div className="flex flex-wrap items-center gap-3 text-sm text-muted-foreground">
        <span>
          {matching.length === 1 ? '1 row' : `${String(matching.length)} rows`}
          {list.usageMeasured ? null : ' · Data per program needs the background helper.'}
        </span>
        {matching.length > SHOWN_AT_FIRST ? (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setAll(!all)
            }}
          >
            {all ? 'Show fewer' : `Show all ${String(matching.length)}`}
          </Button>
        ) : null}
      </div>
    </>
  )
}

function Row({ row, list, now }: { row: OpenConnection; list: OpenConnectionList; now: Date }) {
  const program = list.about.programs[row.program]
  const website = row.remoteKind === 'website' ? list.about.websites[row.remoteName] : undefined
  const words = dataWords(row)
  return (
    <tr className="align-top">
      <th scope="row" className="px-[22px] py-3 font-semibold">
        <span className="break-words">{row.program}</span>
        {program ? (
          <>
            {' '}
            <AboutPopover name={row.program} about={program} kind="program" />
          </>
        ) : null}
        {row.connections > 1 ? (
          <p className="mt-0.5 text-[13px] font-normal text-muted-foreground">
            {String(row.connections)} connections
          </p>
        ) : null}
      </th>
      <td className="px-3 py-3">
        <p className="break-all">
          {placeName(row)}
          {website ? (
            <>
              {' '}
              <AboutPopover name={row.remoteName} about={website} kind="website" />
            </>
          ) : null}
        </p>
        <p className="mt-0.5 text-[13px] break-all text-muted-foreground">{placeDetail(row)}</p>
      </td>
      <td className="px-3 py-3 whitespace-nowrap tabular-nums">{openedText(row)}</td>
      <td className="px-3 py-3 whitespace-nowrap">{openForText(row, now)}</td>
      <td className="px-[22px] py-3 whitespace-nowrap tabular-nums">
        {words === null || row.receivedBytes === null || row.sentBytes === null ? (
          <span aria-label="Not measured">–</span>
        ) : (
          <span aria-label={words} className="inline-flex items-center gap-3">
            <span className="inline-flex items-center gap-1">
              <Icon name="down" size={14} className="text-chart" />
              {formatBytes(row.receivedBytes)}
            </span>
            <span className="inline-flex items-center gap-1">
              <Icon name="up" size={14} className="text-chart2" />
              {formatBytes(row.sentBytes)}
            </span>
          </span>
        )}
      </td>
    </tr>
  )
}

/** Says why some rows only have an address, when a program looks names up in its own way. */
function NoNames({ programs }: { programs: string[] }) {
  const last = programs.at(-1) ?? ''
  const who = programs.length === 1 ? last : `${programs.slice(0, -1).join(', ')} and ${last}`
  return (
    <Notice tone="neutral" icon="globe" title="Some websites have no name here">
      <p>
        {who} looks up website names in its own way, so Windows does not tell SpiderRed which names
        it asked for. The rows show the address instead. HTTPS is not the reason: SpiderRed never
        reads what you open.{' '}
        <TextLink to="/learn" hash="question-no-website-name">
          Why is that?
        </TextLink>
      </p>
    </Notice>
  )
}
