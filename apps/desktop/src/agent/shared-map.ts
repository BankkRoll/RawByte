/**
 * Values that two screens show at the same time, such as the unsent message of a conversation that is
 * open in the side panel and in the center.
 */
export class SharedMap<Key, Value> {
  readonly #values = new Map<Key, Value>()
  readonly #listeners = new Set<() => void>()

  /** Reads a value. It stays the same object until somebody sets another one. */
  get(key: Key): Value | undefined {
    return this.#values.get(key)
  }

  /** Replaces a value, or forgets it. */
  set(key: Key, value: Value | undefined): void {
    if (value === undefined) this.#values.delete(key)
    else this.#values.set(key, value)
    for (const listener of this.#listeners) listener()
  }

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }
}
