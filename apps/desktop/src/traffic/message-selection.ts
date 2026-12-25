import type { ExchangeId, SideInput } from "./source"

/** Where selected bytes are. */
export type SelectedPlace = {
  id: ExchangeId
  side: SideInput
  /** Null when the view shows the message in another form, so that the bytes have no exact place. */
  range: { offset: number; length: number; decoded: boolean } | null
}

/** Remembers which bytes of a message are selected, for actions that work on them. */
export class MessageSelection {
  readonly #listeners = new Set<() => void>()
  #owner: string | null = null
  #read: (() => Uint8Array) | null = null
  #place: SelectedPlace | null = null

  /**
   * Takes over the selection of one message, or its end. The latest selection counts.
   *
   * @param owner Names the message, so that only the one that set a selection ends it.
   * @param read Returns the selected bytes. Null means that nothing is selected any more.
   * @param place Where they are.
   */
  set(
    owner: string,
    read: (() => Uint8Array) | null,
    place: SelectedPlace | null = null
  ): void {
    if (read === null && this.#owner !== owner) return
    this.#owner = read === null ? null : owner
    this.#read = read
    this.#place = read === null ? null : place
    for (const listener of this.#listeners) listener()
  }

  /** Whether something is selected. */
  readonly isSet = (): boolean => this.#read !== null

  /** Where the selection is, or null. */
  readonly place = (): SelectedPlace | null => this.#place

  /** Returns a copy of the selected bytes, or null. */
  read(): Uint8Array | null {
    return this.#read?.() ?? null
  }

  /** Hears each change until the returned function is called. */
  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener)
    return () => {
      this.#listeners.delete(listener)
    }
  }
}
