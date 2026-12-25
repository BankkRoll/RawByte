import type { AiLabels } from "@rawbyte/ui/lib/ai-labels"

import { a } from "@/messages/agent"

import { whole } from "./format.ts"

/** The fixed texts of the chat components. */
export const AI_LABELS: AiLabels = {
  conversation: a("ui.conversation"),
  table: a("ui.table"),
  jumpToEnd: a("ui.jumpToEnd"),
  moreBelow: a("ui.moreBelow"),
  copy: a("ui.copy"),
  copied: a("ui.copied"),
  copiedWithoutHidden: (count) => a("ui.copiedWithoutHidden", { count }),
  copyExact: a("ui.copyExact"),
  hiddenCharacters: (count) =>
    a("ui.hiddenCharacters", { count: whole(count) }),
  showMoreLines: (count) => a("ui.showMoreLines", { count: whole(count) }),
  showMoreText: a("ui.showMoreText"),
  opensOutside: (host) => a("ui.opensOutside", { host }),
  image: a("ui.image"),
  citation: (mark) => a("ui.citation", { mark }),
  unknownSource: a("ui.unknownSource"),
  isDone: a("ui.isDone"),
  isNotDone: a("ui.isNotDone"),
  exitCode: (code) => a("ui.exitCode", { code }),
  required: a("ui.required"),
  libraryFrames: (count) => a("ui.libraryFrames", { count }),
}
