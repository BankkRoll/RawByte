/** Small choices that this browser remembers. Storage can be blocked, and then nothing is kept. */

/** Reads a choice, or `null` when there is none. */
export function recall(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

/** Keeps a choice for the next page and the next visit. */
export function remember(key: string, value: string): void {
  try {
    localStorage.setItem(key, value)
  } catch {
    // The choice then lasts until the next page.
  }
}
