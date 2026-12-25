import { a } from "@/messages/agent"

import type { Cost, Model, Time } from "./source.ts"

const COMPACT = new Intl.NumberFormat("en", {
  notation: "compact",
  maximumFractionDigits: 1,
})
const WHOLE = new Intl.NumberFormat("en")
const CLOCK = new Intl.DateTimeFormat("en", {
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
})
const DAY = new Intl.DateTimeFormat("en", { month: "short", day: "numeric" })
const FULL = new Intl.DateTimeFormat("en", {
  dateStyle: "medium",
  timeStyle: "short",
  hourCycle: "h23",
})
const DAY_MS = 86_400_000

/** Writes a number of tokens, such as `12.3K`. */
export function tokens(count: number): string {
  return COMPACT.format(count)
}

/** Writes a number with separators. */
export function whole(count: number): string {
  return WHOLE.format(count)
}

/** Writes a duration, such as `340 ms`, `4.2 s` or `3 min 5 s`. */
export function duration(milliseconds: number): string {
  if (milliseconds < 1_000) return `${Math.round(milliseconds)} ms`
  if (milliseconds < 59_950) return `${(milliseconds / 1_000).toFixed(1)} s`
  const seconds = Math.round(milliseconds / 1_000)
  return `${Math.floor(seconds / 60)} min ${seconds % 60} s`
}

/** Writes an amount. Small ones keep the digits that make them different from zero. */
export function cost({ amount, currency }: Pick<Cost, "amount" | "currency">) {
  try {
    return new Intl.NumberFormat("en", {
      style: "currency",
      currency,
      maximumFractionDigits: amount > 0 && amount < 0.1 ? 4 : 2,
    }).format(amount)
  } catch {
    // An engine or provider can name a currency that the system does not know.
    return `${amount} ${currency}`
  }
}

/** Writes the clock time of today, and the date of earlier days. */
export function moment(time: Time, now: Time): string {
  return new Date(time).toDateString() === new Date(now).toDateString()
    ? CLOCK.format(time)
    : `${DAY.format(time)}, ${CLOCK.format(time)}`
}

/** Writes date and time in full. */
export function fullTime(time: Time): string {
  return FULL.format(time)
}

/** Writes a size in bytes, such as `1.4 MB`. */
export function bytes(size: number): string {
  if (size < 1_024) return `${size} B`
  if (size < 1_048_576) return `${(size / 1_024).toFixed(1)} KB`
  return `${(size / 1_048_576).toFixed(1)} MB`
}

/** The part of the history that a conversation belongs to. */
export type Age = "today" | "yesterday" | "week" | "older"

/** Sorts a time into the headings of the history, by calendar day. */
export function ageOf(time: Time, now: Time): Age {
  const midnight = new Date(now).setHours(0, 0, 0, 0)
  if (time >= midnight) return "today"
  if (time >= midnight - DAY_MS) return "yesterday"
  return time >= midnight - 6 * DAY_MS ? "week" : "older"
}

/**
 * Lists what is known about a model.
 *
 * Something that nobody stated is left out. It must never read like a "no".
 */
export function modelFacts(model: Model): string[] {
  const { price } = model
  return [
    model.build,
    model.is_loaded === true && a("model.loaded"),
    model.context_size !== null &&
      a("model.contextSize", { size: tokens(model.context_size) }),
    model.can_see_images === true && a("model.vision"),
    model.can_use_tools === true && a("model.tools"),
    model.can_use_tools === false && a("model.noTools"),
    (model.thinking === "switchable" || model.thinking === "always") &&
      a("model.thinking"),
    price !== null &&
      a("model.price", {
        input: cost({ amount: price.input, currency: price.currency }),
        output: cost({ amount: price.output, currency: price.currency }),
      }),
    model.retires !== null &&
      a("model.retires", { date: DAY.format(model.retires) }),
  ].filter((fact) => typeof fact === "string")
}

/** Reads a whole number between two limits, or returns null. */
export function readCount(
  text: string,
  most: number,
  least = 1
): number | null {
  if (!/^\d{1,9}$/.test(text.trim())) return null
  const count = Number.parseInt(text, 10)
  return count >= least && count <= most ? count : null
}
