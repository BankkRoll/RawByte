/** Writes sizes, times and dates in the short form of tables. */

const UNITS = ["B", "KB", "MB", "GB", "TB"] as const

/** Writes a number of bytes, such as `1.4 KB`. One KB is 1,000 bytes. */
export function formatSize(bytes: number): string {
  let value = bytes
  let unit = 0
  // 999.95 would be written as 1000.0, which belongs to the next unit.
  while (value >= (unit === 0 ? 1_000 : 999.95) && unit < UNITS.length - 1) {
    value /= 1_000
    unit += 1
  }
  return `${unit === 0 ? value : value.toFixed(1)} ${UNITS[unit] ?? ""}`
}

/** Writes a duration, such as `148 ms` or `2.35 s`. */
export function formatDuration(milliseconds: number): string {
  return milliseconds < 1_000
    ? `${Math.round(milliseconds)} ms`
    : `${(milliseconds / 1_000).toFixed(2)} s`
}

const pad = (value: number, length = 2) => String(value).padStart(length, "0")

/** Writes the time of day, with milliseconds, in the time zone of the computer. */
export function formatTime(timestamp: number): string {
  const date = new Date(timestamp)
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`
}

/** Writes a day and time, with seconds. */
export function formatMoment(timestamp: number): string {
  const date = new Date(timestamp)
  return `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${formatTime(timestamp).slice(0, 8)}`
}

/** Writes a whole number with separators. */
export function formatCount(count: number): string {
  return count.toLocaleString("en-US")
}
