import { describe, expect, it } from 'vitest'

import { SseParser } from './sse'

describe('SseParser', () => {
  it('finds an event when its blank line arrives', () => {
    const parser = new SseParser()
    expect(parser.push('event: devices.changed\ndata: {}\n')).toEqual([])
    expect(parser.push('\n')).toEqual(['devices.changed'])
  })

  it('finds several events in one piece, in order', () => {
    const parser = new SseParser()
    const text = 'event: a\ndata: {}\n\nevent: b\ndata: {}\n\n'
    expect(parser.push(text)).toEqual(['a', 'b'])
  })

  it('copes with a piece that ends in the middle of a line', () => {
    const parser = new SseParser()
    expect(parser.push('event: netw')).toEqual([])
    expect(parser.push('ork.changed\ndata: {}\n\n')).toEqual(['network.changed'])
  })

  it('understands every kind of line ending, even when split between pieces', () => {
    expect(new SseParser().push('event: a\r\ndata: {}\r\n\r\n')).toEqual(['a'])
    // A lone "\r" ends a line too. The last one waits in case a "\n" follows.
    expect(new SseParser().push('event: b\rdata: {}\r\r\n')).toEqual(['b'])
    const split = new SseParser()
    expect(split.push('event: c\r')).toEqual([])
    expect(split.push('\ndata: {}\r')).toEqual([])
    expect(split.push('\n\r\n')).toEqual(['c'])
  })

  it('skips comments such as the keep-alive', () => {
    const parser = new SseParser()
    expect(parser.push(': keep-alive\n\n')).toEqual([])
    expect(parser.push(':\n\nevent: a\ndata: {}\n\n')).toEqual(['a'])
  })

  it('ignores a message that has no event name', () => {
    const parser = new SseParser()
    expect(parser.push('data: {}\n\n')).toEqual([])
  })

  it('does not carry a name over to the next message', () => {
    const parser = new SseParser()
    expect(parser.push('event: a\ndata: {}\n\ndata: {}\n\n')).toEqual(['a'])
  })

  it('accepts a name without the space after the colon', () => {
    const parser = new SseParser()
    expect(parser.push('event:a\ndata:{}\n\n')).toEqual(['a'])
  })
})
