import { CopyButton } from "@rawbyte/ui/components/ai/copy-button"
import { Confirmation, FactList } from "@rawbyte/ui/components/ai/confirmation"
import { UntrustedText } from "@rawbyte/ui/components/untrusted-text"
import { shownHost } from "@rawbyte/ui/lib/untrusted-text"

import { ForeignContents } from "@/approval/question-body"
import { a } from "@/messages/agent"
import { q } from "@/messages/approval"

/**
 * Asks before a link of the conversation opens outside, and shows where it really goes.
 *
 * It has the focus from the start, because the person has just used the link.
 */
export function AddressQuestion({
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
    <div
      data-slot="address-question"
      className="flex min-h-0 flex-col"
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.repeat) return
        event.stopPropagation()
        onClose()
      }}
    >
      <Confirmation
        heading={a("address.heading")}
        sentence={a("address.title")}
        isHighRisk={false}
        subject={address}
        cautions={[
          a("address.text"),
          ...(host.isInternational ? [a("address.international")] : []),
        ]}
        moreBelow={q("moreBelow")}
        isBusy={false}
        facts={
          <ForeignContents>
            <FactList
              facts={[
                {
                  label: a("address.host"),
                  value: <span className="font-medium">{host.text}</span>,
                },
                {
                  label: a("address.full"),
                  value: <UntrustedText text={address} limit={Infinity} />,
                },
              ]}
            />
            <div className="flex justify-end">
              <CopyButton text={address} />
            </div>
          </ForeignContents>
        }
        actions={[
          {
            id: "close",
            label: a("address.close"),
            variant: "outline",
            hasFocus: true,
            onPress: onClose,
          },
          {
            id: "open",
            label: a("address.open"),
            variant: "default",
            needsEnd: true,
            onPress: () => {
              onOpen()
              onClose()
            },
          },
        ]}
      />
    </div>
  )
}
