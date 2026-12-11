import { cva, type VariantProps } from 'class-variance-authority'
import type { ComponentProps, ReactNode } from 'react'

import { cn } from '@/lib/utils'

import { Icon, type IconName } from './icon'

const chipStyles = cva(
  'inline-flex items-center gap-[5px] rounded-full px-[9px] py-0.5 text-xs leading-[18px] font-semibold whitespace-nowrap',
  {
    variants: {
      tone: {
        neutral: 'bg-surface2 text-text2',
        good: 'bg-good-bg text-good',
        warn: 'bg-warn-bg text-warn',
        new: 'bg-new text-on-new',
        news: 'bg-news-bg text-news',
        brand: 'bg-brand-tint text-brand-text',
        line: 'bg-transparent text-muted-foreground shadow-[inset_0_0_0_1px_var(--border2)]',
      },
    },
    defaultVariants: { tone: 'neutral' },
  },
)

export type ChipTone = NonNullable<VariantProps<typeof chipStyles>['tone']>

/** A small pill with a word, and an icon when colour must not be the only signal. */
export function Chip({
  tone,
  icon,
  className,
  children,
  ...props
}: ComponentProps<'span'> & { tone?: ChipTone; icon?: IconName }) {
  return (
    <span className={cn(chipStyles({ tone }), className)} {...props}>
      {icon ? <Icon name={icon} size={14} /> : null}
      {children}
    </span>
  )
}

/** A rounded square that holds an icon. */
export function Tile({
  icon,
  size = 48,
  tone = 'brand',
  className,
}: {
  icon: IconName
  size?: number
  tone?: 'brand' | 'neutral' | 'good' | 'warn'
  className?: string
}) {
  const tones = {
    brand: 'bg-brand-tint text-brand-text',
    neutral: 'bg-surface2 text-text2',
    good: 'bg-good-bg text-good',
    warn: 'bg-warn-bg text-warn',
  } as const
  return (
    <span
      aria-hidden="true"
      style={{ width: size, height: size }}
      className={cn(
        'flex shrink-0 items-center justify-center rounded-[14px]',
        tones[tone],
        className,
      )}
    >
      <Icon name={icon} size={Math.round(size * 0.5)} />
    </span>
  )
}

/** A filled dot for online, a ring for away. The words next to it carry the meaning. */
export function StatusDot({ online, className }: { online: boolean; className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        'box-border size-[9px] shrink-0 rounded-full',
        online ? 'bg-good' : 'border-[1.5px] border-muted-foreground',
        className,
      )}
    />
  )
}

/** A big number with a label under it. */
export function Stat({
  value,
  label,
  className,
}: {
  value: ReactNode
  label: ReactNode
  className?: string
}) {
  return (
    <div className={cn('min-w-0', className)}>
      <div className="text-[28px] leading-none font-semibold tracking-tight tabular-nums">
        {value}
      </div>
      <div className="mt-1.5 text-[13px] text-muted-foreground">{label}</div>
    </div>
  )
}

/** Labels and values in two columns. */
export function Facts({ className, ...props }: ComponentProps<'dl'>) {
  return (
    <dl
      className={cn(
        'm-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-[18px] gap-y-2.5 text-sm',
        className,
      )}
      {...props}
    />
  )
}

/** One label and value of `Facts`. */
export function Fact({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="m-0 min-w-0 break-words">{children}</dd>
    </>
  )
}

/** A small card for one fact, with where it came from under it. */
export function FactCard({
  label,
  value,
  source,
}: {
  label: ReactNode
  value: ReactNode
  source?: ReactNode
}) {
  return (
    <div className="rounded-2xl border border-border bg-surface2 px-4 py-3.5">
      <div className="text-[13px] text-muted-foreground">{label}</div>
      <div className="mt-1 font-semibold break-words">{value}</div>
      {source ? <div className="mt-1 text-xs text-muted-foreground">{source}</div> : null}
    </div>
  )
}
