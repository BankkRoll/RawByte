import {
  CaretRightIcon,
  MagnifyingGlassIcon,
  XIcon,
} from "@phosphor-icons/react/ssr"
import type { ReactNode } from "react"

import type { DocPage } from "../content/pages.ts"
import { GROUPS, SECTIONS } from "../content/schema.ts"
import { href } from "../href.ts"

/** Address of the sidebar, for the button that opens it on a small screen. */
export const SIDEBAR_ID = "docs-pages"

/**
 * All pages of the documentation. Only the section of the open page is unfolded. On a small screen
 * the same list is a panel, which the browser opens and closes without scripts.
 */
export function Sidebar(props: {
  pages: readonly DocPage[]
  current?: DocPage
}) {
  const { pages, current } = props
  return (
    <nav
      className="sidebar"
      id={SIDEBAR_ID}
      popover="auto"
      aria-label="Documentation"
    >
      <div className="sidebar-head">
        <button
          type="button"
          className="search-button needs-script"
          data-open-search
        >
          <MagnifyingGlassIcon size={14} aria-hidden="true" />
          <span>Search</span>
        </button>
        <button
          type="button"
          className="icon-button"
          popoverTarget={SIDEBAR_ID}
          popoverTargetAction="hide"
          aria-label="Close the list of pages"
        >
          <XIcon size={16} aria-hidden="true" />
        </button>
      </div>
      <a
        className="sidebar-home"
        href={href("/docs/")}
        {...(current ? {} : { "aria-current": "page" as const })}
      >
        Overview
      </a>
      {SECTIONS.map((section) => {
        const inside = pages.filter((page) => page.section === section)
        const isOpen = current?.section === section
        return (
          <Fold key={section} name={section} isOpen={isOpen}>
            {inside.some((page) => page.group !== null) ? (
              GROUPS.map((group) => (
                <Fold
                  key={group}
                  name={group}
                  isOpen={isOpen && current.group === group}
                >
                  <Links
                    pages={inside.filter((page) => page.group === group)}
                    current={current}
                  />
                </Fold>
              ))
            ) : (
              <Links pages={inside} current={current} />
            )}
          </Fold>
        )
      })}
      {/* `renderDocument` puts the script here. It runs before the first paint. */}
      <script data-inline="sidebar" />
    </nav>
  )
}

function Fold(props: { name: string; isOpen: boolean; children: ReactNode }) {
  return (
    <details open={props.isOpen} data-fold={props.name}>
      <summary>
        <CaretRightIcon size={10} aria-hidden="true" />
        {props.name}
      </summary>
      {props.children}
    </details>
  )
}

function Links(props: {
  pages: readonly DocPage[]
  current: DocPage | undefined
}) {
  return (
    <ul>
      {props.pages.map((page) => (
        <li key={page.path}>
          <a
            href={href(page.path)}
            {...(page === props.current
              ? { "aria-current": "page" as const }
              : {})}
          >
            {page.nav}
          </a>
        </li>
      ))}
    </ul>
  )
}
