import { CopyIcon } from "@phosphor-icons/react/ssr"

import { Contents } from "../components/contents.tsx"
import { DocsBar } from "../components/docs-bar.tsx"
import { Frame } from "../components/frame.tsx"
import { Sidebar } from "../components/sidebar.tsx"
import type { DocPage } from "../content/pages.ts"
import { href } from "../href.ts"
import type { Highlight } from "../markdown/highlight.ts"
import { Markdown } from "../markdown/markdown.tsx"
import { REPOSITORY_URL } from "../../site.config.ts"

/** One documentation page with its sidebar and contents. */
export function DocsPage(props: {
  page: DocPage
  pages: readonly DocPage[]
  highlight: Highlight
}) {
  const { page, pages, highlight } = props
  const index = pages.indexOf(page)
  const hasContents = page.headings.length > 1
  return (
    <Frame isDocs>
      <div className="docs">
        <DocsBar title={page.title} hasPages hasContents={hasContents} />
        <Sidebar pages={pages} current={page} />
        <main id="main-content" tabIndex={-1}>
          <article className="prose">
            <PageHead page={page} />
            <Markdown page={page} highlight={highlight} />
          </article>
          <nav className="pager" aria-label="Previous and next page">
            <Neighbor page={pages[index - 1]} label="Previous" />
            <Neighbor page={pages[index + 1]} label="Next" />
          </nav>
        </main>
        {hasContents && <Contents headings={page.headings} />}
      </div>
    </Frame>
  )
}

function PageHead({ page }: { page: DocPage }) {
  const source = href(`${page.path.slice(0, -1)}.md`)
  return (
    <div className="page-head">
      <nav className="breadcrumb" aria-label="Breadcrumb">
        <ol className="trail">
          <li>
            <a href={href("/docs/")}>Docs</a>
          </li>
          <li>
            <a href={href(`/docs/#${page.section.toLowerCase()}`)}>
              {page.section}
            </a>
          </li>
          {page.group !== null && <li>{page.group}</li>}
        </ol>
      </nav>
      <h1>{page.title}</h1>
      <p className="page-lead">{page.description}</p>
      <p className="page-tools">
        <button type="button" className="needs-script" data-copy-page={source}>
          <CopyIcon size={14} aria-hidden="true" />
          <span>Copy page</span>
        </button>
        <a href={source}>Markdown</a>
        <a
          href={`${REPOSITORY_URL}/edit/main/apps/site/src/content/docs/${page.file}`}
        >
          Edit on GitHub
        </a>
      </p>
    </div>
  )
}

function Neighbor(props: { page: DocPage | undefined; label: string }) {
  const { page, label } = props
  if (!page) return null
  return (
    <a href={href(page.path)} rel={label === "Next" ? "next" : "prev"}>
      <span>{label}</span>
      <strong>{page.title}</strong>
      <span>{page.description}</span>
    </a>
  )
}
