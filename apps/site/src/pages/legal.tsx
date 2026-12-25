import { Contents } from "../components/contents.tsx"
import { Frame } from "../components/frame.tsx"
import type { LegalPage as Page } from "../content/pages.ts"
import type { Highlight } from "../markdown/highlight.ts"
import { Markdown } from "../markdown/markdown.tsx"
import { REPOSITORY_URL } from "../../site.config.ts"

const DATE = new Intl.DateTimeFormat("en-US", {
  dateStyle: "long",
  timeZone: "UTC",
})

/** The privacy policy or the terms of service. */
export function LegalPage(props: { page: Page; highlight: Highlight }) {
  const { page, highlight } = props
  return (
    <Frame>
      <div className="docs legal">
        <main id="main-content" tabIndex={-1}>
          <article className="prose">
            <div className="page-head">
              <h1>{page.title}</h1>
              <p className="page-lead">{page.description}</p>
              <p className="effective">
                Effective{" "}
                <time dateTime={page.effective}>
                  {DATE.format(new Date(page.effective))}
                </time>
                .{" "}
                <a
                  href={`${REPOSITORY_URL}/commits/main/apps/site/src/content/legal/${page.file}`}
                >
                  Earlier versions
                </a>
              </p>
              <Contents headings={page.headings} />
            </div>
            <Markdown page={page} highlight={highlight} />
          </article>
        </main>
        <aside className="contents">
          <Contents headings={page.headings} />
        </aside>
      </div>
    </Frame>
  )
}
