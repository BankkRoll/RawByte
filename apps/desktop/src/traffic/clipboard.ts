import { toast } from "sonner"

import { t } from "@/messages"

import { exactTextOf } from "./format/bytes"
import { formatSize } from "./formats"

/** Largest content that goes to the clipboard, in bytes. Larger ones can stop other programs. */
export const MAX_COPIED_BYTES = 8_388_608

const refuse = (description: string) =>
  toast.error(t("traffic.copyFailed"), { description })

/** Copies text and says whether it worked. */
export async function copyText(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text)
    toast.success(t("traffic.copied"), { id: "copied" })
  } catch {
    refuse(t("traffic.copyFailedClipboard"))
  }
}

/** The forms in which bytes can be copied. */
export type CopyForm = "text" | "base64" | "hex"

/** Writes bytes in a form, or returns null when that form would change them. */
export function writeBytes(bytes: Uint8Array, form: CopyForm): string | null {
  if (form === "text") return exactTextOf(bytes)
  if (form === "hex") {
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join(
      " "
    )
  }
  let binary = ""
  for (let at = 0; at < bytes.length; at += 32_768) {
    binary += String.fromCharCode(...bytes.subarray(at, at + 32_768))
  }
  return btoa(binary)
}

/** Copies bytes exactly, or explains why that is not possible. */
export async function copyBytes(
  bytes: Uint8Array,
  form: CopyForm,
  hasMore = false
): Promise<void> {
  if (hasMore || bytes.length > MAX_COPIED_BYTES) {
    refuse(t("message.tooLargeToCopy", { size: formatSize(MAX_COPIED_BYTES) }))
    return
  }
  const text = writeBytes(bytes, form)
  if (text === null) refuse(t("message.notText"))
  else await copyText(text)
}
