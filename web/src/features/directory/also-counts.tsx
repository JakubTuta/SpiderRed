import { cn } from '@/lib/utils'

/** How many website names a group shows. The server sends up to twenty. */
const SHOWN_NAMES = 3

/** The names that a row stands for, when it stands for several (one service or one owner). */
export function AlsoCounts({ names, className }: { names: string[]; className?: string }) {
  if (names.length === 0) return null
  return (
    <p className={cn('text-xs break-all text-muted-foreground', className)}>
      Also counts: {names.slice(0, SHOWN_NAMES).join(', ')}
      {names.length > SHOWN_NAMES ? ' and more' : ''}
    </p>
  )
}
