/** The id of the heading for one word. Links to `/learn#word-router` jump to it. */
export function wordAnchor(id: string): string {
  return `word-${id}`
}
