import type { ReactNode } from 'react'

import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { GLOSSARY, type GlossaryId } from '@/lib/glossary'

import { Icon } from './icon'

/**
 * A small "?" button that explains a technical word in plain language.
 * `label` names the button for screen readers, for example "What is an IP address?".
 */
export function HelpTip({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          aria-label={label}
          className="inline-flex rounded-full align-middle text-muted-foreground hover:text-foreground"
        >
          <Icon name="unknown" size={16} />
        </button>
      </TooltipTrigger>
      <TooltipContent className="max-w-64">{children}</TooltipContent>
    </Tooltip>
  )
}

/** A "?" button that explains one glossary word. The text comes from `lib/glossary.ts`. */
export function GlossaryTip({ term }: { term: GlossaryId }) {
  const entry = GLOSSARY[term]
  return <HelpTip label={entry.question}>{entry.short}</HelpTip>
}
