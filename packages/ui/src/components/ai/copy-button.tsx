import * as React from "react"
import { CheckIcon, CopyIcon } from "@phosphor-icons/react"

import { Button } from "@rawbyte/ui/components/button"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"
import { copyableCode, countHidden } from "@rawbyte/ui/lib/prose"

const FEEDBACK_MS = 2_000

/**
 * Copies text. Hidden characters are left out, unless the person asks for the exact text.
 *
 * @param props.isExact Copies every character and shows that as its label.
 */
export function CopyButton({
  text,
  isExact = false,
}: {
  text: string
  isExact?: boolean
}) {
  const labels = useAiLabels()
  const [isCopied, setIsCopied] = React.useState(false)
  React.useEffect(() => {
    if (!isCopied) return undefined
    const timer = setTimeout(() => setIsCopied(false), FEEDBACK_MS)
    return () => clearTimeout(timer)
  }, [isCopied])

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(isExact ? text : copyableCode(text))
      setIsCopied(true)
    } catch {
      setIsCopied(false)
    }
  }
  const hidden = isCopied && !isExact ? countHidden(text) : 0
  const result = hidden > 0 ? labels.copiedWithoutHidden(hidden) : labels.copied

  return (
    <>
      <Button
        variant="ghost"
        size={isExact ? "xs" : "icon-xs"}
        aria-label={isExact ? undefined : labels.copy}
        onClick={() => void copy()}
      >
        {isCopied ? <CheckIcon /> : isExact ? null : <CopyIcon />}
        {isExact && labels.copyExact}
      </Button>
      <span role="status" className="sr-only">
        {isCopied ? result : ""}
      </span>
    </>
  )
}
