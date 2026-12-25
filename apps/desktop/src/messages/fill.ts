/** Puts values into the `{name}` places of a message. A place without a value stays as it is. */
export function fill(
  message: string,
  values: Readonly<Record<string, string | number>>
): string {
  return message.replace(/\{(\w+)\}/g, (placeholder, name: string) =>
    Object.hasOwn(values, name) ? String(values[name]) : placeholder
  )
}
