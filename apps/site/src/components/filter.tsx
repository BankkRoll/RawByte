import { FunnelIcon } from "@phosphor-icons/react/ssr"
import type { ReactNode } from "react"

/**
 * Tables with a field that hides the rows without the typed words.
 *
 * @param props.label What is filtered, such as `fields`.
 */
export function Filter(props: { label: string; children: ReactNode }) {
  return (
    <div className="filter" data-filter>
      <div className="filter-bar needs-script">
        <FunnelIcon size={14} aria-hidden="true" />
        <input
          type="text"
          aria-label={`Filter ${props.label}`}
          placeholder={`Filter ${props.label}`}
          autoComplete="off"
          spellCheck={false}
        />
        <span role="status" />
      </div>
      {props.children}
    </div>
  )
}
