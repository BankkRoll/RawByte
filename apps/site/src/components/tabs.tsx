import type { ReactNode } from "react"

import { SYSTEMS } from "../markdown/parts.ts"

/**
 * The same step for each operating system. The page shows the one that was chosen last, or the one
 * that it runs on. Without scripts, all of them stand below each other.
 *
 * @param props.children One entry for each system, in the order of `SYSTEMS`.
 */
export function Tabs(props: {
  id: string
  label: string
  children: readonly ReactNode[]
}) {
  const { id, label, children } = props
  return (
    <div className="tabs" data-tabs aria-label={label}>
      <div className="tab-list needs-script">
        {SYSTEMS.map((system) => (
          <button
            key={system}
            type="button"
            id={`${id}-${system.toLowerCase()}`}
            aria-controls={`${id}-${system.toLowerCase()}-panel`}
            data-system={system.toLowerCase()}
          >
            {system}
          </button>
        ))}
      </div>
      {SYSTEMS.map((system, index) => (
        <div
          key={system}
          className="tab-panel"
          id={`${id}-${system.toLowerCase()}-panel`}
          data-system={system.toLowerCase()}
        >
          <p className="part-label">{system}</p>
          {children[index]}
        </div>
      ))}
    </div>
  )
}
