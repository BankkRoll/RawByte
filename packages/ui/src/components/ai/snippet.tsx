import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"

/** One line to copy, such as a command that starts a local model server. */
export function Snippet({ text, label }: { text: string; label: string }) {
  return (
    <div
      data-slot="snippet"
      className="flex h-(--control-height) w-full min-w-0 items-center border bg-muted/40 pr-1 pl-2 text-xs/5"
    >
      <code aria-label={label} className="min-w-0 flex-1 truncate">
        <UntrustedText text={text} hasTitle />
      </code>
      <CopyButton text={text} />
    </div>
  )
}
