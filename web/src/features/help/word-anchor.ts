/** The id of the heading for one word. Links to `/learn#word-router` jump to it. */
export function wordAnchor(id: string): string {
  return `word-${id}`
}

/** The id of one common question. Links to `/learn#question-no-website-name` open it. */
export function questionAnchor(id: string): string {
  return `question-${id}`
}
