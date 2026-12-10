import { describe, expect, it } from 'vitest'

import { SseParser } from './sse'

describe('SseParser', () => {
  it('finds an event when its blank line arrives', () => {
    const parser = new SseParser()
    expect(parser.push('event: devices.changed\ndata: {}\n')).toEqual([])
    expect(parser.push('\n')).toEqual([{ name: 'devices.changed', data: '{}' }])
  })

  it('finds several events in one piece, in order', () => {
    const parser = new SseParser()
    const text = 'event: a\ndata: {}\n\nevent: b\ndata: {}\n\n'
    expect(parser.push(text)).toEqual([
      { name: 'a', data: '{}' },
      { name: 'b', data: '{}' },
    ])
  })

  it('copes with a piece that ends in the middle of a line', () => {
    const parser = new SseParser()
    expect(parser.push('event: netw')).toEqual([])
    expect(parser.push('ork.changed\ndata: {}\n\n')).toEqual([
      { name: 'network.changed', data: '{}' },
    ])
  })

  it('understands every kind of line ending, even when split between pieces', () => {
    expect(new SseParser().push('event: a\r\ndata: {}\r\n\r\n')).toEqual([
      { name: 'a', data: '{}' },
    ])
    // A lone "\r" ends a line too. The last one waits in case a "\n" follows.
    expect(new SseParser().push('event: b\rdata: {}\r\r\n')).toEqual([{ name: 'b', data: '{}' }])
    const split = new SseParser()
    expect(split.push('event: c\r')).toEqual([])
    expect(split.push('\ndata: {}\r')).toEqual([])
    expect(split.push('\n\r\n')).toEqual([{ name: 'c', data: '{}' }])
  })

  it('skips comments such as the keep-alive', () => {
    const parser = new SseParser()
    expect(parser.push(': keep-alive\n\n')).toEqual([])
    expect(parser.push(':\n\nevent: a\ndata: {}\n\n')).toEqual([{ name: 'a', data: '{}' }])
  })

  it('ignores a message that has no event name', () => {
    const parser = new SseParser()
    expect(parser.push('data: {}\n\n')).toEqual([])
  })

  it('does not carry a name over to the next message', () => {
    const parser = new SseParser()
    expect(parser.push('event: a\ndata: {}\n\ndata: {}\n\n')).toEqual([{ name: 'a', data: '{}' }])
  })

  it('accepts a name without the space after the colon', () => {
    const parser = new SseParser()
    expect(parser.push('event:a\ndata:{}\n\n')).toEqual([{ name: 'a', data: '{}' }])
  })

  it('hands over the data of an event, joined when it has several lines', () => {
    const parser = new SseParser()
    expect(parser.push('event: live.changed\ndata: {"a":1}\n\n')).toEqual([
      { name: 'live.changed', data: '{"a":1}' },
    ])
    expect(parser.push('event: x\ndata: one\ndata: two\n\n')).toEqual([
      { name: 'x', data: 'one\ntwo' },
    ])
  })

  it('gives an event without data an empty string, and does not carry data to the next', () => {
    const parser = new SseParser()
    expect(parser.push('event: a\n\nevent: b\ndata: {}\n\n')).toEqual([
      { name: 'a', data: '' },
      { name: 'b', data: '{}' },
    ])
    expect(parser.push('data: stray\n\nevent: c\n\n')).toEqual([{ name: 'c', data: '' }])
  })
})
