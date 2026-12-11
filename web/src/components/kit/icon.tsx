import type { SVGProps } from 'react'

import { cn } from '@/lib/utils'

import { ICON_PATHS, type IconName } from './icon-paths'

export type { IconName }

type IconProps = Omit<SVGProps<SVGSVGElement>, 'name'> & {
  name: IconName
  /** Pixel size. The icons are drawn on a 24-unit grid. */
  size?: number
}

/** One of the app's line icons. Hidden from screen readers unless it gets an `aria-label`. */
export function Icon({ name, size = 20, className, ...props }: IconProps) {
  const labelled = props['aria-label'] !== undefined
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden={labelled ? undefined : true}
      role={labelled ? 'img' : undefined}
      className={cn('shrink-0', className)}
      {...props}
    >
      <path d={ICON_PATHS[name]} />
    </svg>
  )
}
