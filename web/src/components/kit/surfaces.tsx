import type { ComponentProps, ReactNode } from 'react'

import { cn } from '@/lib/utils'

/** A white card with a thin border. */
export function Card({ className, ...props }: ComponentProps<'div'>) {
  return (
    <div className={cn('rounded-[20px] border border-border bg-surface', className)} {...props} />
  )
}

/** A card with the standard padding and spacing, for a block of a page. */
export function Section({ className, ...props }: ComponentProps<'section'>) {
  return (
    <section
      className={cn(
        'flex flex-col gap-[18px] rounded-[20px] border border-border bg-surface p-6 px-7',
        className,
      )}
      {...props}
    />
  )
}

/** The page title, with a short line under it and room for actions on the right. */
export function PageHeader({
  title,
  subtitle,
  children,
}: {
  title: string
  subtitle?: ReactNode
  children?: ReactNode
}) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-4">
      <div className="min-w-0">
        <h1 className="text-[32px] leading-[1.15] font-semibold tracking-tight">{title}</h1>
        {subtitle ? <p className="mt-2 leading-relaxed text-muted-foreground">{subtitle}</p> : null}
      </div>
      {children ? <div className="flex flex-wrap items-center gap-3">{children}</div> : null}
    </header>
  )
}

/** The title of a block, with a muted line under it and room for an action on the right. */
export function SectionHeader({
  title,
  hint,
  children,
  as: Heading = 'h2',
}: {
  title: ReactNode
  hint?: ReactNode
  children?: ReactNode
  as?: 'h2' | 'h3'
}) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-3">
      <div className="min-w-0">
        <Heading className="text-[19px] leading-snug font-semibold tracking-tight">{title}</Heading>
        {hint ? <p className="mt-1 text-sm leading-relaxed text-muted-foreground">{hint}</p> : null}
      </div>
      {children}
    </div>
  )
}

/** Rows that sit inside a card and are split by thin lines. */
export function RowList({ className, ...props }: ComponentProps<'div'>) {
  return <div className={cn('divide-y divide-line', className)} {...props} />
}

/** One row of a `RowList`. */
export function Row({ className, ...props }: ComponentProps<'div'>) {
  return <div className={cn('flex items-center gap-4 px-[22px] py-3.5', className)} {...props} />
}

/** The page column. `wide` is for the map. */
export function PageColumn({
  wide,
  className,
  ...props
}: ComponentProps<'div'> & { wide?: boolean }) {
  return (
    <div
      className={cn(
        'mx-auto flex flex-col gap-6 px-6 pt-8 pb-14 md:px-10',
        wide ? 'max-w-[1400px]' : 'max-w-[1080px]',
        className,
      )}
      {...props}
    />
  )
}
