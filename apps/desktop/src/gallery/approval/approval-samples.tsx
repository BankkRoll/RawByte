import * as React from "react"
import { AiLabelsContext } from "@rawbyte/ui/lib/ai-labels"

import { AddressQuestion } from "@/agent/address-question"
import { AI_LABELS } from "@/agent/labels"
import { ApprovalView } from "@/approval/approval-view"
import { QuitQuestion } from "@/approval/quit-question"
import { PermissionSettings } from "@/permissions/permission-settings"
import { PermissionsContext } from "@/permissions/permissions-context"

import { createMemoryPermissions } from "../permissions/memory-permissions"
import { addressOf } from "../traffic/messages"
import { type ApprovalSample, createMemoryApprovals } from "./memory-approvals"
import {
  HOSTILE_APPROVAL,
  LONG_APPROVAL,
  REPLAY_APPROVAL,
  SCOPE_APPROVAL,
} from "./samples"

const nothing = () => undefined

function Sample({ sample }: { sample: ApprovalSample }) {
  const [source] = React.useState(() => {
    const approvals = createMemoryApprovals(nothing)
    approvals.add(sample)
    return approvals
  })
  return (
    <ApprovalView
      approval={sample.approval}
      source={source}
      className="max-h-120"
    />
  )
}

function Permissions() {
  const [source] = React.useState(createMemoryPermissions)
  return (
    <PermissionsContext value={source}>
      <div className="w-full">
        <PermissionSettings />
      </div>
    </PermissionsContext>
  )
}

/** Every kind of approval, and the page that manages permissions. */
export const APPROVAL_SAMPLES: Readonly<Record<string, () => React.ReactNode>> =
  {
    "approval/request": () => <Sample sample={REPLAY_APPROVAL} />,
    "approval/scope": () => <Sample sample={SCOPE_APPROVAL} />,
    "approval/hostile": () => <Sample sample={HOSTILE_APPROVAL} />,
    "approval/long": () => <Sample sample={LONG_APPROVAL} />,
    "approval/address": () => (
      <AiLabelsContext value={AI_LABELS}>
        <div className="w-full">
          <AddressQuestion
            address={`${addressOf("\u0430pple.sample.test")}/login?next=/orders`}
            onClose={nothing}
            onOpen={nothing}
          />
        </div>
      </AiLabelsContext>
    ),
    "approval/quit": () => <QuitQuestion running={2} onAnswer={nothing} />,
    "settings/permissions": () => <Permissions />,
  }
