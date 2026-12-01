type Listener = () => void

/** A stand-in for the browser's `EventSource` that tests can drive by hand. */
export class FakeEventSource {
  static readonly instances: FakeEventSource[] = []

  readonly url: string
  closed = false
  private readonly listeners = new Map<string, Listener[]>()

  constructor(url: string) {
    this.url = url
    FakeEventSource.instances.push(this)
  }

  addEventListener(name: string, listener: Listener): void {
    this.listeners.set(name, [...(this.listeners.get(name) ?? []), listener])
  }

  close(): void {
    this.closed = true
  }

  /** Pretends the server sent an event (or that the connection opened or failed). */
  emit(name: string): void {
    for (const listener of this.listeners.get(name) ?? []) listener()
  }
}
