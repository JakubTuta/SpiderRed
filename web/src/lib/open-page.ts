/**
 * The desktop app asks the page to open a page, for example when a notification about a new
 * device is clicked. It sends this DOM event on `window`; the path is in `detail`.
 */
export const OPEN_PAGE_EVENT = 'spiderred:open-page'

/** The pages a notification may lead to: a device, the device list, Blocking, The past. */
const OPENABLE = /^\/(?:devices(?:\/\d+)?|blocking|past)$/

/** The path in an open-page event, or `null` when it is not a page we open. */
export function openablePath(event: Event): string | null {
  if (!(event instanceof CustomEvent)) return null
  // `detail` is `any` on a CustomEvent; the check below makes it a known string.
  const detail: unknown = event.detail
  return typeof detail === 'string' && OPENABLE.test(detail) ? detail : null
}

/** Calls `open` for every valid open-page event. Returns the function that stops listening. */
export function listenForOpenPage(open: (path: string) => void): () => void {
  const onEvent = (event: Event) => {
    const path = openablePath(event)
    if (path !== null) open(path)
  }
  window.addEventListener(OPEN_PAGE_EVENT, onEvent)
  return () => {
    window.removeEventListener(OPEN_PAGE_EVENT, onEvent)
  }
}
