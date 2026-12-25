import { Contents } from "../components/contents.tsx"
import { Frame } from "../components/frame.tsx"
import type { DocPage } from "../content/pages.ts"
import { SECTIONS } from "../content/schema.ts"
import { href } from "../href.ts"
import type { Highlight } from "../markdown/highlight.ts"
import { Markdown } from "../markdown/markdown.tsx"
import { REPOSITORY_URL } from "../../site.config.ts"

function Sidebar(props: { pages: readonly DocPage[]; current?: string }) {
  return (
    <nav className="sidebar" aria-label="Documentation">
      {SECTIONS.map((section) => (
        <section key={section}>
          <h2>{section}</h2>
          <ul>
            {props.pages
              .filter((page) => page.section === section)
              .map((page) => (
                <li key={page.path}>
                  <a
                    href={href(page.path)}
                    {...(page.path === props.current
                      ? { "aria-current": "page" as const }
                      : {})}
                  >
                    {page.title}
                  </a>
                </li>
              ))}
          </ul>
        </section>
      ))}
    </nav>
  )
}

/** One documentation page with its sidebar and contents. */
export function DocsPage(props: {
  page: DocPage
  pages: readonly DocPage[]
  highlight: Highlight
}) {
  const { page, pages, highlight } = props
  const index = pages.indexOf(page)
  const previous = pages[index - 1]
  const next = pages[index + 1]
  return (
    <Frame isDocs>
      <div className="docs">
        <details className="docs-menu">
          <summary>
            <span>{page.section}</span> {page.title}
          </summary>
          <Sidebar pages={pages} current={page.path} />
        </details>
        <Sidebar pages={pages} current={page.path} />
        <main id="main-content" tabIndex={-1}>
          <article className="prose">
            <div className="page-head">
              <h1>{page.title}</h1>
              <p className="page-lead">{page.description}</p>
            </div>
            <Markdown page={page} highlight={highlight} />
          </article>
          <p className="edit">
            <a
              href={`${REPOSITORY_URL}/edit/main/apps/site/src/content/docs/${page.file}`}
            >
              Edit this page on GitHub
            </a>
          </p>
          <nav className="pager" aria-label="Pages">
            {previous && (
              <a href={href(previous.path)} rel="prev">
                <span>Previous</span>
                {previous.title}
              </a>
            )}
            {next && (
              <a href={href(next.path)} rel="next">
                <span>Next</span>
                {next.title}
              </a>
            )}
          </nav>
        </main>
        <aside className="contents">
          {page.headings.length > 0 && <Contents headings={page.headings} />}
        </aside>
      </div>
    </Frame>
  )
}

/** The list of all documentation pages. */
export function DocsIndex({ pages }: { pages: readonly DocPage[] }) {
  return (
    <Frame isDocs>
      <main id="main-content" tabIndex={-1} className="docs-index">
        <div className="page-head">
          <h1>Documentation</h1>
          <p className="page-lead">
            Install Rawbyte, run a first authorized test, and look up every
            area, query field, check and limit.
          </p>
        </div>
        {SECTIONS.map((section) => (
          <section key={section}>
            <h2>{section}</h2>
            <ul>
              {pages
                .filter((page) => page.section === section)
                .map((page) => (
                  <li key={page.path}>
                    <a href={href(page.path)}>{page.title}</a>
                    <p>{page.description}</p>
                  </li>
                ))}
            </ul>
          </section>
        ))}
      </main>
    </Frame>
  )
}
