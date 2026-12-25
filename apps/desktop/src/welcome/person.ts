/** What the person told Rawbyte about themselves. */
import { cleanName } from "./state.ts"
import { webviewStore, type WelcomeStore } from "./store.ts"

/**
 * Reads the name that the AI uses for the person.
 *
 * SECURITY: it becomes part of a prompt. It is one line of at most 40 characters without control,
 * direction or invisible characters, also when the stored file was changed by hand. It is still
 * text that a person typed, so a prompt must quote it as data.
 *
 * @returns The name, or null when there is none.
 */
export function personName(store: WelcomeStore = webviewStore): string | null {
  return store.load().answers.name || null
}

/**
 * Changes the name, or removes it with an empty text.
 *
 * @returns The name as it was stored.
 * @throws When it cannot be stored.
 */
export async function savePersonName(
  name: string,
  store: WelcomeStore = webviewStore
): Promise<string> {
  const state = store.load()
  const clean = cleanName(name)
  await store.save({ ...state, answers: { ...state.answers, name: clean } })
  return clean
}
