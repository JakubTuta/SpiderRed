import type { NamedLookup } from '@/api/generated/NamedLookup'
import { Chip } from '@/components/kit/labels'
import { AboutPopover } from '@/features/directory/about-popover'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { plural } from '@/lib/format'

/** The line under a name: what it is, the website name, and how many more names it counts. */
function detailLine(item: NamedLookup): string {
  const parts: string[] = []
  if (item.about?.explanation) parts.push(item.about.explanation)
  const [first, ...rest] = item.includes
  if (showsOriginalName(item.name, item.about)) parts.push(item.name)
  else if (first !== undefined && first !== item.name) parts.push(first)
  if (rest.length > 0) parts.push(`and ${plural(rest.length, 'more name')}`)
  return parts.join(' · ')
}

/** Website names a device asked for, most asked first, with "how many times" on the right. */
export function NamedLookupRows({
  items,
  otherLookups,
  renderAction,
}: {
  items: readonly NamedLookup[]
  otherLookups: number
  /** A control after the count of one name, such as "Block". */
  renderAction?: (item: NamedLookup) => React.ReactNode
}) {
  return (
    <div className="flex flex-col">
      <ol className="divide-y divide-line">
        {items.map((item) => {
          const line = detailLine(item)
          return (
            <li key={item.name} className="flex items-start justify-between gap-4 py-3.5">
              <div className="min-w-0">
                <p className="flex flex-wrap items-center gap-x-2 font-semibold break-all">
                  {displayTitle(item.name, item.about)}
                  {item.about ? (
                    <AboutPopover name={item.name} about={item.about} kind="website" />
                  ) : null}
                </p>
                {line ? (
                  <p className="mt-0.5 text-[13px] break-all text-muted-foreground">{line}</p>
                ) : null}
              </div>
              <div className="flex shrink-0 flex-col items-end gap-1.5">
                <span className="font-semibold tabular-nums">{plural(item.lookups, 'time')}</span>
                {item.blocked > 0 ? (
                  <Chip icon="ban">
                    {item.blocked >= item.lookups
                      ? 'All blocked'
                      : `${String(item.blocked)} blocked`}
                  </Chip>
                ) : null}
                {renderAction?.(item)}
              </div>
            </li>
          )
        })}
      </ol>
      {otherLookups > 0 ? (
        <p className="border-t border-line pt-3.5 text-sm text-muted-foreground">
          and {plural(otherLookups, 'other lookup')} for names that are asked for less often.
        </p>
      ) : null}
    </div>
  )
}
