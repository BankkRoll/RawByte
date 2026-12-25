import type * as React from "react"

import { BrandMark } from "@/frame/brand-mark"
import { StopButton } from "@/frame/stop-button"
import {
  ApprovalState,
  EmptyState,
  ErrorState,
  HostileContentState,
  LargeBodyState,
  LoadingState,
  LowStorageState,
  ModelRefusalState,
  NoMatchState,
  OfflineState,
  PartialState,
  RateLimitedState,
  RemovedState,
  ScopeBlockedState,
} from "@/states/screen-states"

const nothing = () => undefined

const inPane = (state: React.ReactNode) => () => (
  <div className="h-96 w-full border">{state}</div>
)

const approval = (
  <ApprovalState
    action="DELETE /v1/orders/1042"
    target="api.sample.test"
    identity="Buyer B"
    risk="High: deletes data"
    expires="In 4 minutes"
    onApproveOnce={nothing}
    onApproveRun={nothing}
    onDeny={nothing}
  />
)

/** Every required screen state, with made-up values. */
export const STATE_SAMPLES: Readonly<Record<string, () => React.ReactNode>> = {
  "state-empty": inPane(
    <EmptyState description="Requests are listed here as they arrive." />
  ),
  "state-loading": inPane(
    <LoadingState name="requests" percent={42} onCancel={nothing} />
  ),
  "state-partial": inPane(
    <PartialState pending="Search in bodies" onCancel={nothing} />
  ),
  "state-no-match": inPane(
    <NoMatchState filters="host:api status:500" onClear={nothing} />
  ),
  "state-error": inPane(
    <ErrorState
      title="The project did not open"
      reason="Another program is using the project file."
      code="store.locked"
      isDataSafe
      onRetry={nothing}
    />
  ),
  "state-offline": inPane(<OfflineState services="Model provider, updates" />),
  "state-scope-blocked": inPane(
    <ScopeBlockedState
      target="billing.sample.test"
      rule={null}
      onEditScope={nothing}
    />
  ),
  "state-approval": inPane(approval),
  "state-in-small-pane": () => (
    <div className="h-40 w-60 border">{approval}</div>
  ),
  "state-model-refusal": inPane(
    <ModelRefusalState
      provider="Sample provider"
      message="I cannot help with this request."
      onStop={nothing}
      onChooseModel={nothing}
    />
  ),
  "state-rate-limited": inPane(
    <RateLimitedState
      seconds={12}
      reason="The target answered 429."
      onCancel={nothing}
      onChangeLimits={nothing}
    />
  ),
  "state-low-storage": inPane(
    <LowStorageState isCapturing={false} space="212 MB" onCleanUp={nothing} />
  ),
  "state-large-body": inPane(
    <LargeBodyState
      shown="64 KB"
      total="48 MB"
      preview={'{"items":[{"id":1},{"id":2},{"id":3}]}'}
      onLoadMore={nothing}
    />
  ),
  "state-hostile": inPane(
    <HostileContentState
      disabled="scripts, forms, network"
      preview={"<script>alert(1)</script><img src=x onerror=alert(1)>"}
      onShowRaw={nothing}
    />
  ),
  "state-removed": inPane(
    <RemovedState
      reason="The request was deleted 2 hours ago."
      onRestore={nothing}
    />
  ),
  "stop-button": () => (
    <div className="flex items-center gap-4">
      <BrandMark />
      <StopButton isTrafficActive={false} />
      <StopButton isTrafficActive />
    </div>
  ),
}
