import { HelpTip } from '@/components/layout/help-tip'
import { GLOSSARY, type GlossaryId } from '@/lib/glossary'

/** A "?" button that explains one glossary word. The text comes from `lib/glossary.ts`. */
export function GlossaryTip({ term }: { term: GlossaryId }) {
  const entry = GLOSSARY[term]
  return <HelpTip label={entry.question}>{entry.short}</HelpTip>
}
