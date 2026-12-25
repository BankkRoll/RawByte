/** Pages of the website that the app links to. They open in the browser of the system. */
import { invoke, isTauri } from "@tauri-apps/api/core"

import pages from "./pages.json" with { type: "json" }

/** The address of each page. The shell reads the same file and knows them by the same names. */
export const PAGES = pages

/** Names one page. */
export type PageName = keyof typeof PAGES

/** Whether the shell has to open pages, because its window refuses every link to the outside. */
export const opensThroughShell: boolean = isTauri()

/**
 * Asks the shell to open a page in the browser of the system.
 *
 * SECURITY: only the name goes to the shell, never an address. A compromised page could otherwise
 * open anything.
 *
 * @throws When the shell cannot open it.
 */
export async function openPage(page: PageName): Promise<void> {
  await invoke("open_page", { page })
}
