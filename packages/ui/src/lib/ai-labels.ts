import * as React from "react"

/** Every fixed text of the chat components. The app supplies them, so that they can be translated. */
export type AiLabels = {
  conversation: string
  table: string
  jumpToEnd: string
  /** Says that a confirmation goes on below what is visible. */
  moreBelow: string
  copy: string
  copied: string
  copiedWithoutHidden: (count: number) => string
  copyExact: string
  hiddenCharacters: (count: number) => string
  showMoreLines: (count: number) => string
  showMoreText: string
  opensOutside: (host: string) => string
  image: string
  citation: (mark: string) => string
  unknownSource: string
  isDone: string
  isNotDone: string
  exitCode: (code: number) => string
  required: string
  /** Names the frames of a stack trace that belong to a library. */
  libraryFrames: (count: number) => string
}

/** Shares the texts with every chat component below it. */
export const AiLabelsContext = React.createContext<AiLabels | null>(null)

/**
 * Reads the texts of the chat components.
 *
 * @throws {Error} When no `AiLabelsContext` is above the component.
 */
export function useAiLabels(): AiLabels {
  const labels = React.useContext(AiLabelsContext)
  if (!labels) throw new Error("useAiLabels needs an AiLabelsContext above it")
  return labels
}
