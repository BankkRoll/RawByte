import * as React from "react"

const MINUTE_MS = 60_000

/** Returns the time, renewed every minute, so that "today" does not stay true for ever. */
export function useNow(): number {
  const [now, setNow] = React.useState(() => Date.now())
  React.useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), MINUTE_MS)
    return () => clearInterval(timer)
  }, [])
  return now
}
