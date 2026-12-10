/** One event of the stream. */
export interface SseEvent {
  name: string
  /** The `data:` lines joined with a newline. Empty when the event had none. */
  data: string
}

/**
 * Reads a server-sent event stream (the `text/event-stream` format) one piece of text at a time.
 *
 * The browser's `EventSource` cannot send an `Authorization` header (ADR-019), so the app reads
 * the stream with `fetch` and uses this to find the events. Most events carry no data (ADR-008);
 * `live.changed` carries one point of the speed chart (ADR-040).
 */
export class SseParser {
  private buffer = ''
  private event = ''
  private data: string[] = []

  /** Feeds the next piece of text. Returns the events it completed, in order. */
  push(chunk: string): SseEvent[] {
    this.buffer += chunk
    const events: SseEvent[] = []
    let lineStart = 0
    for (let i = 0; i < this.buffer.length; i += 1) {
      const char = this.buffer.charAt(i)
      if (char !== '\n' && char !== '\r') continue
      // A "\r" at the very end may be the first half of "\r\n": wait for the next piece.
      if (char === '\r' && i === this.buffer.length - 1) break
      const line = this.buffer.slice(lineStart, i)
      if (char === '\r' && this.buffer.charAt(i + 1) === '\n') i += 1
      lineStart = i + 1
      this.readLine(line, events)
    }
    this.buffer = this.buffer.slice(lineStart)
    return events
  }

  private readLine(line: string, events: SseEvent[]): void {
    if (line === '') {
      // A blank line ends an event.
      if (this.event !== '') events.push({ name: this.event, data: this.data.join('\n') })
      this.event = ''
      this.data = []
      return
    }
    // A line that starts with a colon is a comment, such as the server's keep-alive.
    if (line.startsWith(':')) return
    const colon = line.indexOf(':')
    const field = colon === -1 ? line : line.slice(0, colon)
    const raw = colon === -1 ? '' : line.slice(colon + 1)
    const value = raw.startsWith(' ') ? raw.slice(1) : raw
    if (field === 'event') this.event = value
    else if (field === 'data') this.data.push(value)
  }
}
