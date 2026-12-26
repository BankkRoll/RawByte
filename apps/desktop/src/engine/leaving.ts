/** The person's answer when the app is about to close while commands run. */
import { invoke } from "@tauri-apps/api/core"

/**
 * Answers the notice `leaving`: quits and stops the running commands, or keeps the app open.
 *
 * Without a question it does nothing. When the person closes the window a second time, the app
 * quits without this answer.
 */
export async function answerQuit(quit: boolean): Promise<void> {
  await invoke("quit_answer", { quit })
}
