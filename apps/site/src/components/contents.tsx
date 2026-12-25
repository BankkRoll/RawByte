import type { Heading } from "../content/pages.ts"

/** Address of the contents, for the button that opens them on a small screen. */
export const CONTENTS_ID = "page-contents"

/**
 * The headings of a page as links. They stand beside a wide page, and open from the bar above a
 * narrow one.
 */
export function Contents({ headings }: { headings: readonly Heading[] }) {
  return (
    <aside className="contents" id={CONTENTS_ID} popover="auto">
      <nav aria-label="On this page">
        <h2>On this page</h2>
        <ul>
          {headings.map((heading) => (
            <li key={heading.id} data-level={heading.level}>
              <a href={`#${heading.id}`}>{heading.text}</a>
            </li>
          ))}
        </ul>
      </nav>
    </aside>
  )
}
