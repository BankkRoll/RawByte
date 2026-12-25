import { en, type MessageKey } from "./en.ts"
import { fill } from "./fill.ts"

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
  return fill(en[key], values)
}
