/** Where the state of the first start is kept. */
import { parseState, type WelcomeState } from "./state.ts"

/**
 * Keeps the state of the first start on this computer.
 *
 * Reading does not wait, so that neither the first start nor the app flashes up before the other.
 * A store that has to wait must load before the page is drawn.
 */
export interface WelcomeStore {
  /** The stored state, or that of a new installation when it is missing or damaged. */
  load: () => WelcomeState
  /**
   * Keeps the state, also after a restart.
   *
   * @throws When it cannot be stored.
   */
  save: (state: WelcomeState) => Promise<void>
}

/** The key in the storage of the webview. */
export const STORAGE_KEY = "rawbyte.welcome"

/** A real state is far smaller. */
const MAX_LENGTH = 4096

/**
 * Keeps the state in the storage of the webview, which lies in the folder for the app's local data.
 *
 * SECURITY: it holds no secret and must never get one. Keys belong in the keychain of the system.
 */
export const webviewStore: WelcomeStore = {
  load: () => {
    try {
      const text = localStorage.getItem(STORAGE_KEY) ?? ""
      return parseState(
        text.length <= MAX_LENGTH ? JSON.parse(text) : undefined
      )
    } catch {
      return parseState(undefined)
    }
  },
  save: async (state) => {
    await Promise.resolve()
    localStorage.setItem(STORAGE_KEY, JSON.stringify(state))
  },
}
