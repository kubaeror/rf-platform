/**
 * Minimal EventSource test double used by SSE hook and router tests.
 *
 * It records constructor calls/listeners and lets tests drive `open`, `error`,
 * and arbitrary named events such as `alert`/`lagged` without a network.
 */
export class FakeEventSource {
  static instances: FakeEventSource[] = []

  static reset(): void {
    FakeEventSource.instances = []
  }

  readonly url: string
  readonly withCredentials: boolean
  readyState = 0
  closed = false
  closeCalls = 0

  private listeners = new Map<
    string,
    Set<EventListenerOrEventListenerObject>
  >()

  constructor(url: string | URL, init?: EventSourceInit) {
    this.url = String(url)
    this.withCredentials = init?.withCredentials ?? false
    FakeEventSource.instances.push(this)
  }

  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | null,
  ): void {
    if (!listener) {
      return
    }

    let set = this.listeners.get(type)
    if (!set) {
      set = new Set()
      this.listeners.set(type, set)
    }
    set.add(listener)
  }

  removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject | null,
  ): void {
    if (!listener) {
      return
    }
    this.listeners.get(type)?.delete(listener)
  }

  close(): void {
    this.closed = true
    this.closeCalls += 1
    this.readyState = 2
  }

  emit(type: string, event: Event = new Event(type)): void {
    const listeners = this.listeners.get(type)
    if (!listeners) {
      return
    }

    for (const listener of [...listeners]) {
      if (typeof listener === 'function') {
        listener.call(this, event)
      } else {
        listener.handleEvent(event)
      }
    }
  }

  emitOpen(): void {
    this.readyState = 1
    this.emit('open', new Event('open'))
  }

  emitError(): void {
    this.readyState = 0
    this.emit('error', new Event('error'))
  }

  emitAlert(payload: unknown): void {
    const data =
      typeof payload === 'string' ? payload : JSON.stringify(payload)
    this.emit('alert', new MessageEvent('alert', { data }))
  }

  emitLagged(): void {
    this.emit('lagged', new MessageEvent('lagged', { data: '{}' }))
  }
}
