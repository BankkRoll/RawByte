import { en, type MessageKey } from "./en.ts"

export type { MessageKey }

/**
 * Returns interface text.
 *
 * @param key The message, checked by the compiler.
 * @param values Text for each `{name}` in the message.
 * @example t("shortcuts.conflict", { action: "Send" })
 */
export function t(
  key: MessageKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return en[key].replace(/\{(\w+)\}/g, (placeholder, name: string) =>
    Object.hasOwn(values, name) ? String(values[name]) : placeholder
  )
}
