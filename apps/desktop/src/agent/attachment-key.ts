import type { Attachment, EvidenceLink } from "./source.ts"

/** Names an attachment, so that the same thing is attached once. */
export function attachmentKey({ kind, id, part }: Attachment): string {
  const range = part?.range
  return [
    kind,
    id,
    part?.side ?? "",
    range ? `${range.offset}+${range.length} ${range.decoded}` : "",
  ].join(":")
}

/** Lets a chip open what it names. A file from the computer has no place in the project. */
export function openable(
  { kind, id, label }: Attachment,
  open: (link: EvidenceLink) => void
): { onOpen?: () => void } {
  return kind === "disk_file" ? {} : { onOpen: () => open({ kind, id, label }) }
}
