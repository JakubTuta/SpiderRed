import type { About } from '@/api/generated/About'

/** Whether the words come from SpiderRed's own list, not from the program file. */
export function isKnown(about: About | null | undefined): about is About {
  return about?.source === 'directory'
}

/**
 * The name to put in a heading. A program that SpiderRed knows gets its common name. A program
 * that only describes itself keeps its file name: it can claim anything, so the claim stays in
 * the "What is this?" box, marked as unchecked.
 */
export function displayTitle(name: string, about: About | null | undefined): string {
  return isKnown(about) ? about.title : name
}

/** Whether to also show the file name or website name under a common name. */
export function showsOriginalName(name: string, about: About | null | undefined): boolean {
  return displayTitle(name, about).toLowerCase() !== name.toLowerCase()
}

/** What a program file says about itself, in one honest sentence. */
export function selfDescription(about: About): string {
  const company = about.madeBy ? `, from ${about.madeBy}` : ''
  return `This program describes itself as “${about.title}”${company}. SpiderRed has not checked this.`
}

/** How SpiderRed knows what it knows, in one honest sentence. */
export function sourceLine(kind: 'program' | 'website', name: string, about: About): string {
  if (about.source === 'programFile') return selfDescription(about)
  if (about.source === 'blockList') {
    return 'SpiderRed does not know this name. It is on a block list that you switched on, and a list can be wrong.'
  }
  return kind === 'program'
    ? `SpiderRed knows this program by its file name, “${name}”. Another program could use the same name.`
    : 'This name comes from a lookup one of your programs made, so it can be wrong.'
}
