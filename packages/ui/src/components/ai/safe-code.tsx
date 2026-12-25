import * as React from "react"
import { WarningIcon } from "@phosphor-icons/react"
import { cn } from "cn"

import { Button } from "@rawbyte/ui/components/button"
import {
  CodeBlock,
  CodeBlockActions,
  CodeBlockContent,
  CodeBlockHeader,
  CodeBlockTitle,
} from "@rawbyte/ui/components/code-block"
import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { useHighlightedCode } from "@rawbyte/ui/hooks/use-highlighted-code"
import { useAiLabels } from "@rawbyte/ui/lib/ai-labels"
import { countHidden } from "@rawbyte/ui/lib/prose"
import { piecesOf } from "@rawbyte/ui/lib/untrusted-text"

/** Lines shown at first, and the most that one press adds. */
const FIRST_LINES = 24
const MORE_LINES = 1_000
/** Characters drawn at most until the reader asks for more. */
const FIRST_CHARACTERS = 20_000
/** Longer code keeps its text and loses its colors, which would cost a second of work. */
const MAX_COLORED = 60_000

/**
 * Code by a model, a tool or a target.
 *
 * Hidden characters are visible as labels, are counted in a warning and are left out when copied.
 * Code of any size opens a piece at a time.
 *
 * @param props.language Such as `python`. Unknown ones stay without colors.
 * @param props.title Replaces the language in the header.
 * @param props.isOpen Whether more of it is on its way.
 */
export const SafeCode = React.memo(function SafeCode({
  text,
  language = "",
  title,
  isOpen = false,
  actions,
  className,
}: {
  text: string
  language?: string
  title?: React.ReactNode
  isOpen?: boolean
  actions?: React.ReactNode
  className?: string
}) {
  const labels = useAiLabels()
  const [extra, setExtra] = React.useState(0)
  const hidden = React.useMemo(() => countHidden(text), [text])
  const { part, rest } = React.useMemo(
    () =>
      beginningOf(
        text,
        FIRST_LINES + extra * MORE_LINES,
        FIRST_CHARACTERS * (1 + extra * 10)
      ),
    [text, extra]
  )
  const isColored =
    hidden === 0 && part.length <= MAX_COLORED && language !== ""

  return (
    <CodeBlock
      size="sm"
      data-open={isOpen || undefined}
      className={cn("my-0", className)}
    >
      <CodeBlockHeader className="h-7 border-b bg-muted/40 px-2! py-0!">
        <CodeBlockTitle className="text-2xs text-muted-foreground!">
          {title ?? (language === "" ? "text" : language)}
        </CodeBlockTitle>
        <CodeBlockActions className="-me-1">
          {actions}
          <CopyButton text={text} />
        </CodeBlockActions>
      </CodeBlockHeader>
      {hidden > 0 && (
        <div className="flex flex-wrap items-center gap-2 border-b px-2 py-1 text-2xs text-warning">
          <WarningIcon className="size-3.5 shrink-0" />
          <span className="flex-1">{labels.hiddenCharacters(hidden)}</span>
          <CopyButton text={text} isExact />
        </div>
      )}
      <CodeBlockContent wrap className="max-h-96">
        {isColored ? (
          <ColoredLines text={part} language={language} />
        ) : (
          <PlainLines text={part} />
        )}
      </CodeBlockContent>
      {rest > 0 && (
        <Button
          variant="ghost"
          size="sm"
          className="w-full border-t border-t-border"
          onClick={() => setExtra((old) => old + 1)}
        >
          {labels.showMoreLines(rest)}
        </Button>
      )}
    </CodeBlock>
  )
})

function ColoredLines({ text, language }: { text: string; language: string }) {
  const lines = useHighlightedCode(text, language)
  return lines.map((line, index) => (
    <span key={index} className="block min-h-lh min-w-0">
      {line}
    </span>
  ))
}

/** Text with labels for hidden characters, as one piece of text wherever nothing is hidden. */
export function PlainLines({ text }: { text: string }) {
  const lines = React.useMemo(
    () =>
      countHidden(text) === 0
        ? null
        : text
            .split("\n")
            .map((line) =>
              piecesOf(line.replaceAll("\t", "  "), line.length * 2)
            ),
    [text]
  )
  if (lines === null) return <span className="min-w-0">{text}</span>
  return lines.map(({ pieces }, index) => (
    <span
      key={index}
      dir="ltr"
      className="block min-h-lh min-w-0 [unicode-bidi:isolate-override]"
    >
      {pieces.map((piece, place) =>
        piece.isMark ? (
          <span key={place} data-mark="" className="bg-muted text-warning">
            {piece.text}
          </span>
        ) : (
          piece.text
        )
      )}
    </span>
  ))
}

/** Cuts text after a number of lines or characters, and counts the lines that are left out. */
function beginningOf(
  text: string,
  lines: number,
  characters: number
): { part: string; rest: number } {
  let end = 0
  for (let count = 0; count < lines; count += 1) {
    const next = text.indexOf("\n", end)
    if (next < 0) {
      end = text.length + 1
      break
    }
    end = next + 1
  }
  const part = text.slice(0, Math.min(Math.max(end - 1, 0), characters))
  if (part.length >= text.trimEnd().length) return { part: text, rest: 0 }
  let rest = 1
  for (
    let at = text.indexOf("\n", part.length + 1);
    at >= 0;
    at = text.indexOf("\n", at + 1)
  ) {
    rest += 1
  }
  return { part, rest }
}
