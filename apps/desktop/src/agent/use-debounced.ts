import * as React from "react"

/** Returns a value after it stopped changing for a moment, so that typing does not ask each time. */
export function useDebounced<T>(value: T, milliseconds = 200): T {
  const [settled, setSettled] = React.useState(value)
  React.useEffect(() => {
    const timer = setTimeout(() => setSettled(value), milliseconds)
    return () => clearTimeout(timer)
  }, [value, milliseconds])
  return settled
}
