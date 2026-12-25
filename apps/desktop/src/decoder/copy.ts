import { toast } from "sonner"

import { d } from "@/messages/decoder"
import { copyBytes, MAX_COPIED_BYTES } from "@/traffic/clipboard"
import type { CopyForm } from "@/traffic/copy/write-bytes"

import type { DecoderStore } from "./store"

/** Copies the whole output of a step, however little of it is on the screen. */
export async function copyOutput(
  store: DecoderStore,
  place: number,
  form: CopyForm
): Promise<void> {
  const size = store.resultOf(place)?.size ?? 0
  if (size > MAX_COPIED_BYTES) {
    await copyBytes(new Uint8Array(), form, true)
    return
  }
  try {
    const { signal } = new AbortController()
    await copyBytes(await store.readAll(place, signal), form)
  } catch (error) {
    toast.error(d("output.failed"), {
      description: error instanceof Error ? error.message : String(error),
    })
  }
}
