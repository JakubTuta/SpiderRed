import { Link } from '@tanstack/react-router'
import { CircleHelp } from 'lucide-react'

import type { About } from '@/api/generated/About'
import { wordAnchor } from '@/features/help/word-anchor'
import { Badge } from '@/components/ui/badge'
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
} from '@/components/ui/popover'
import { GLOSSARY } from '@/lib/glossary'

import { displayTitle, isKnown, sourceLine } from './about-text'
import { categoryInfo } from './categories'

interface AboutPopoverProps {
  /** The name the list shows: a program's file name or a website name. */
  name: string
  about: About
  kind: 'program' | 'website'
}

/**
 * A small "?" button that opens a box saying what a program or website is. It is a popover, not
 * a tooltip, so it can hold a link to the Learn page.
 */
export function AboutPopover({ name, about, kind }: AboutPopoverProps) {
  const title = displayTitle(name, about)
  const word = about.category ? categoryInfo(about.category).word : undefined

  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-label={`What is ${title}?`}
          className="inline-flex rounded-full align-middle text-muted-foreground hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
        >
          <CircleHelp className="size-4" aria-hidden="true" />
        </button>
      </PopoverTrigger>
      <PopoverContent aria-label={`About ${title}`} className="w-80 space-y-2 text-sm">
        <PopoverHeader>
          <PopoverTitle className="break-all">{title}</PopoverTitle>
          {about.category ? (
            <Badge variant="secondary">{categoryInfo(about.category).label}</Badge>
          ) : null}
        </PopoverHeader>
        {about.explanation ? <p>{about.explanation}</p> : null}
        {isKnown(about) && about.madeBy ? (
          <p className="text-muted-foreground">Made by {about.madeBy}.</p>
        ) : null}
        <PopoverDescription>{sourceLine(kind, name, about)}</PopoverDescription>
        {word ? (
          <Link
            to="/learn"
            hash={wordAnchor(word)}
            className="inline-block font-medium underline underline-offset-4"
          >
            {GLOSSARY[word].question}
          </Link>
        ) : null}
      </PopoverContent>
    </Popover>
  )
}
