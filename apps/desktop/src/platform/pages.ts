/** Pages of the website that the app links to. They open in the browser of the system. */
import { invoke, isTauri } from "@tauri-apps/api/core"

/** The address of each page. The shell knows them by the same names. */
export const PAGES = {
  terms: "https://bankkroll.github.io/RawByte/terms/",
  privacy: "https://bankkroll.github.io/RawByte/privacy/",
  first_test: "https://bankkroll.github.io/RawByte/docs/start/first-test/",
  https_capture:
    "https://bankkroll.github.io/RawByte/docs/start/certificate-setup/",
  connect_ai: "https://bankkroll.github.io/RawByte/docs/guides/connect-ai/",
} as const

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
