import { StopIcon } from "@phosphor-icons/react"
import { ActionButton } from "@rawbyte/ui/components/action-button"

import { useActions } from "@/actions/action-context"
import { STOP_ACTION } from "@/actions/actions"
import { t } from "@/messages"

/**
 * Stops all target traffic. It stays visible at every window size.
 *
 * @param props.isTrafficActive Fills the button while requests are going out.
 */
export function StopButton({ isTrafficActive }: { isTrafficActive: boolean }) {
  const { run, reasonFor, shortcutFor } = useActions()
  return (
    <ActionButton
      label={t("action.scope.stopAll")}
      shortcut={shortcutFor(STOP_ACTION)}
      unavailable={isTrafficActive ? undefined : reasonFor(STOP_ACTION)}
      variant={isTrafficActive ? "stop" : "destructive"}
      onClick={() => run(STOP_ACTION)}
    >
      <StopIcon weight="fill" />
      {t("topBar.stop")}
    </ActionButton>
  )
}
