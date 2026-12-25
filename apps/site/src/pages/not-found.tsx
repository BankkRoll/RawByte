import { MagnifyingGlassIcon } from "@phosphor-icons/react/ssr"

import { Frame } from "../components/frame.tsx"
import { href } from "../href.ts"

/** Shown for every address that does not exist. */
export function NotFound() {
  return (
    <Frame>
      <main id="main-content" tabIndex={-1} className="not-found">
        <p className="not-found-code">404 Not Found</p>
        <h1>There is no page at this address</h1>
        <p>
          It may have moved. Search for it, or look at the{" "}
          <a href={href("/docs/#all-pages")}>list of all pages</a> or the{" "}
          <a href={href("/")}>start page</a>.
        </p>
        <button
          type="button"
          className="front-search needs-script"
          data-open-search
        >
          <MagnifyingGlassIcon size={18} aria-hidden="true" />
          <span>Search the documentation</span>
          <kbd>/</kbd>
        </button>
      </main>
    </Frame>
  )
}
