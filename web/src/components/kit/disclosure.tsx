import { Collapsible } from 'radix-ui'
import type { ReactNode } from 'react'

import { cn } from '@/lib/utils'

import { Icon } from './icon'

/** A row that opens and closes to show more. For details most people do not need. */
export function Disclosure({
  title,
  meta,
  defaultOpen,
  children,
  className,
}: {
  title: ReactNode
  /** A short word on the right of the title, such as a count. */
  meta?: ReactNode
  defaultOpen?: boolean
  children: ReactNode
  className?: string
}) {
  return (
    <Collapsible.Root defaultOpen={defaultOpen} className={className}>
      <Collapsible.Trigger className="group flex w-full items-center justify-between gap-4 rounded-xl bg-transparent px-[22px] py-4 text-left text-[15px] font-semibold hover:bg-hover">
        <span>{title}</span>
        <span className="flex items-center gap-3 text-sm font-medium text-muted-foreground">
          {meta}
          <Icon
            name="chevD"
            size={18}
            className={cn('transition-transform group-data-[state=open]:rotate-180')}
          />
        </span>
      </Collapsible.Trigger>
      <Collapsible.Content className="px-[22px] pb-5">{children}</Collapsible.Content>
    </Collapsible.Root>
  )
}
