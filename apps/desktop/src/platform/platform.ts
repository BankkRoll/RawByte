import type { Platform } from "@/actions/chords"

/**
 * Names the operating system from the engine's user agent.
 *
 * @param userAgent Such as `navigator.userAgent`.
 */
export function platformOf(userAgent: string): Platform {
  if (userAgent.includes("Windows")) return "windows"
  return userAgent.includes("Mac OS X") ? "macos" : "linux"
}

/** The operating system the app runs on. */
export const PLATFORM: Platform = platformOf(navigator.userAgent)
