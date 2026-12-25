import { ListIcon, TextAlignLeftIcon } from "@phosphor-icons/react/ssr"

import { CONTENTS_ID } from "./contents.tsx"
import { SIDEBAR_ID } from "./sidebar.tsx"

/**
 * The bar above a page that is too narrow for its sidebar or its contents.
 *
 * @param props.title Name of the open page.
 * @param props.hasPages Whether there is a sidebar to open.
 */
export function DocsBar(props: {
  title: string
  hasPages: boolean
  hasContents: boolean
}) {
  return (
    <div className="docs-bar">
      {props.hasPages && (
        <button
          type="button"
          className="bar-pages"
          popoverTarget={SIDEBAR_ID}
          aria-label="All pages"
        >
          <ListIcon size={16} aria-hidden="true" />
        </button>
      )}
      <span className="bar-title">{props.title}</span>
      {props.hasContents && (
        <button
          type="button"
          className="bar-contents"
          popoverTarget={CONTENTS_ID}
        >
          <TextAlignLeftIcon size={14} aria-hidden="true" />
          On this page
        </button>
      )}
    </div>
  )
}
