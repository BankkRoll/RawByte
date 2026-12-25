import type { EvidenceLink, Message, Part, Plan, Specialist } from "./source.ts"

/** What a conversation has produced so far. */
export type Overview = {
  plan: { message: Message["id"]; plan: Plan } | null
  specialists: { id: string; specialist: Specialist }[]
  /** Newest first, each one once. */
  evidence: EvidenceLink[]
}

/** Pieces of evidence that are listed at most. */
const MOST_EVIDENCE = 100

function linksOf(part: Part): readonly EvidenceLink[] {
  if (part.kind === "tool") return part.call.links
  return part.kind === "text"
    ? part.sources.map(({ evidence }) => evidence)
    : []
}

/** Collects the newest plan, the specialists of its run and the evidence that was used. */
export function overviewOf(messages: readonly Message[]): Overview {
  const overview: Overview = { plan: null, specialists: [], evidence: [] }
  const known = new Set<string>()
  for (const message of messages.toReversed()) {
    for (const part of message.parts.toReversed()) {
      if (part.kind === "plan") {
        overview.plan ??= { message: message.id, plan: part.plan }
      } else if (part.kind === "specialist" && overview.plan === null) {
        overview.specialists.unshift({
          id: part.id,
          specialist: part.specialist,
        })
      }
      for (const link of linksOf(part)) {
        const key = `${link.kind}:${link.id}`
        if (known.has(key) || known.size >= MOST_EVIDENCE) continue
        known.add(key)
        overview.evidence.push(link)
      }
    }
    if (overview.plan !== null && known.size >= MOST_EVIDENCE) break
  }
  return overview
}
