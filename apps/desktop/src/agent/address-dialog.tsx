import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@rawbyte/ui/components/alert-dialog"
import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { FactList } from "@rawbyte/ui/components/ai/confirmation"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { shownHost } from "@rawbyte/ui/lib/untrusted-text"

import { a } from "@/messages/agent"

/** Shows where a link really goes, and opens it only after a yes. */
export function AddressDialog({
  address,
  onClose,
  onOpen,
}: {
  address: string
  onClose: () => void
  onOpen: () => void
}) {
  const host = shownHost(new URL(address).host)
  return (
    <AlertDialog
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose()
      }}
    >
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{a("address.title")}</AlertDialogTitle>
          <AlertDialogDescription>{a("address.text")}</AlertDialogDescription>
        </AlertDialogHeader>
        <div className="flex min-w-0 flex-col gap-2 border p-2 text-xs/5">
          <FactList
            facts={[
              {
                label: a("address.host"),
                value: <span className="font-medium">{host.text}</span>,
              },
              {
                label: a("address.full"),
                value: (
                  <span className="block max-h-32 overflow-y-auto">
                    <UntrustedText text={address} limit={4_000} />
                  </span>
                ),
              },
            ]}
          />
          {host.isInternational && (
            <p className="text-warning">{a("address.international")}</p>
          )}
          <div className="flex justify-end">
            <CopyButton text={address} />
          </div>
        </div>
        <AlertDialogFooter>
          <AlertDialogCancel>{a("chat.cancel")}</AlertDialogCancel>
          <AlertDialogAction variant="outline" onClick={onOpen}>
            {a("address.open")}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
