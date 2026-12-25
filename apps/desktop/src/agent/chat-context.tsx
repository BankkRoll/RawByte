import * as React from "react"

import { a } from "@/messages/agent"

import { ChatError, type ChatSource, type EvidenceLink } from "./source.ts"

/** What every part of the chat can do. */
export type Chat = {
  source: ChatSource
  /** Carries out a call and shows its failure above the input. */
  attempt: (call: Promise<unknown>) => void
  /** Asks the person before an address opens outside. */
  askAddress: (address: string) => void
  openEvidence: (link: EvidenceLink) => void
  /** Lets a screen reader say the result of what the person just did. */
  say: (text: string) => void
}

/** Shares the source and the common actions with every part of the chat. */
export const ChatContext = React.createContext<Chat | null>(null)

/**
 * Reads what the parts of the chat share.
 *
 * @throws {Error} When the component is outside the chat.
 */
export function useChat(): Chat {
  const chat = React.useContext(ChatContext)
  if (!chat) throw new Error("useChat needs a ChatContext above it")
  return chat
}

/** Returns the reason of a failed call and what to do next, ready to display. */
export function reasonOf(error: unknown): string {
  if (!(error instanceof Error) || error.message === "") {
    return a("chat.unknownError")
  }
  return error instanceof ChatError && error.next !== null
    ? `${error.message} ${error.next}`
    : error.message
}
