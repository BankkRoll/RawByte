import * as React from "react"

import { a } from "@/messages/agent"

import type { ChatSource, EvidenceLink } from "./source.ts"

/** What every part of the chat can do. */
export type Chat = {
  source: ChatSource
  /** Carries out a call and shows its failure above the input. */
  attempt: (call: Promise<unknown>) => void
  /** Asks the person before an address opens outside. */
  askAddress: (address: string) => void
  openEvidence: (link: EvidenceLink) => void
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

/** Returns the reason of a failed call, ready to display. */
export function reasonOf(error: unknown): string {
  return error instanceof Error && error.message !== ""
    ? error.message
    : a("chat.unknownError")
}
