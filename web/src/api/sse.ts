/**
 * Reads a server-sent event stream (the `text/event-stream` format) one piece of text at a time.
 *
 * The browser's `EventSource` cannot send an `Authorization` header (ADR-019), so the app reads
 * the stream with `fetch` and uses this to find the events. Only the event name matters: events
 * carry no data (ADR-008).
 */
export class SseParser {
  private buffer = ''
  private event = ''

  /** Feeds the next piece of text. Returns the names of the events it completed, in order. */
  push(chunk: string): string[] {
    this.buffer += chunk
    const names: string[] = []
    let lineStart = 0
    for (let i = 0; i < this.buffer.length; i += 1) {
      const char = this.buffer.charAt(i)
      if (char !== '\n' && char !== '\r') continue
      // A "\r" at the very end may be the first half of "\r\n": wait for the next piece.
      if (char === '\r' && i === this.buffer.length - 1) break
      const line = this.buffer.slice(lineStart, i)
      if (char === '\r' && this.buffer.charAt(i + 1) === '\n') i += 1
      lineStart = i + 1
      this.readLine(line, names)
    }
    this.buffer = this.buffer.slice(lineStart)
    return names
  }

  private readLine(line: string, names: string[]): void {
    if (line === '') {
      // A blank line ends an event.
      if (this.event !== '') names.push(this.event)
      this.event = ''
      return
    }
    // A line that starts with a colon is a comment, such as the server's keep-alive.
    if (line.startsWith(':')) return
    const colon = line.indexOf(':')
    const field = colon === -1 ? line : line.slice(0, colon)
    if (field !== 'event') return
    const value = colon === -1 ? '' : line.slice(colon + 1)
    this.event = value.startsWith(' ') ? value.slice(1) : value
  }
}
