/** The front page of the documentation. */

import { ArrowRightIcon, MagnifyingGlassIcon } from "@phosphor-icons/react/ssr"
import type { ReactNode } from "react"

import { APPROVALS, SITUATIONS } from "../components/approvals.tsx"
import { DocsBar } from "../components/docs-bar.tsx"
import { Figure } from "../components/figure.tsx"
import { Frame } from "../components/frame.tsx"
import { Sidebar } from "../components/sidebar.tsx"
import type { DocPage } from "../content/pages.ts"
import { GROUPS, SECTIONS } from "../content/schema.ts"
import { rowsOf, stepsOf } from "../content/table-rows.ts"
import { SAMPLES } from "../data/samples.ts"
import { href } from "../href.ts"
import { SYSTEMS } from "../markdown/parts.ts"

const FIELDS = "/docs/reference/query-fields/"
const LANGUAGE = "/docs/reference/query-language/"
const SHORTCUTS = "/docs/reference/keyboard-shortcuts/"
const LIMITS = "/docs/reference/limits/"
const PERMISSIONS = "/docs/concepts/permissions-and-approvals/"
const VERIFY = "/docs/start/verify-a-download/"
const CERTIFICATE = "/docs/start/certificate-setup/"
const FIRST_TEST = "/docs/start/first-test/"

const QUICK_LINKS = [
  ["Query fields", FIELDS],
  ["Shortcuts", SHORTCUTS],
  ["Limits", LIMITS],
  ["Permissions", PERMISSIONS],
  ["Troubleshooting", "/docs/guides/troubleshooting/"],
] as const

/** What a person wants to do, and the page that shows how. */
const GOALS = [
  [
    "Test",
    [
      ["Find data that one account should not see", "workbench/access-matrix"],
      ["Change one request and send it again", "workbench/replay"],
      ["Try many values in one place", "workbench/fuzz"],
      ["Catch a weakness that shows nothing", "workbench/callbacks"],
      ["Learn why a firewall blocked a request", "packs/waf-lab"],
      ["Turn a suspicion into a report", "workbench/findings"],
    ],
  ],
  [
    "Connect",
    [
      ["Record a phone, terminal or container", "guides/capture-sources"],
      ["Give work to an AI agent", "guides/connect-ai"],
      ["Keep AI on this computer", "guides/ai-privacy"],
      ["Use Claude Code or Codex", "guides/connect-an-mcp-client"],
      ["Run checks in CI", "guides/scan-in-ci"],
      ["Run the engine on a server", "guides/self-host-engine"],
    ],
  ],
  [
    "Switch and extend",
    [
      ["Move from Burp Suite", "guides/move-from-burp"],
      ["Move from Caido", "guides/move-from-caido"],
      ["Write a check of your own", "guides/write-a-pack"],
      ["Automate with a script", "workbench/scripts"],
      ["Practice without permission", "project/practice-labs"],
      ["Build it from source", "project/build-from-source"],
    ],
  ],
] as const

const SITUATIONS_SHOWN = [
  "change_local",
  "send_read",
  "send_change",
  "high_risk",
  "out_of_scope",
  "change_controls",
]

const PICTURES = [
  ["traffic", "workbench/traffic", "Traffic", "lists every request"],
  ["agent", "workbench/ai-agent", "Agent", "works inside the same scope"],
  ["decoder", "workbench/decoder", "Decoder", "shows every step"],
] as const

/** Shows where to start, what to do and what to look up. */
export function DocsIndex({ pages }: { pages: readonly DocPage[] }) {
  return (
    <Frame isDocs>
      <div className="docs docs-front">
        <DocsBar title="Documentation" hasPages hasContents={false} />
        <Sidebar pages={pages} />
        <main id="main-content" tabIndex={-1}>
          <div className="front-head">
            <h1>Documentation</h1>
            <button
              type="button"
              className="front-search needs-script"
              data-open-search
            >
              <MagnifyingGlassIcon size={18} aria-hidden="true" />
              <span>Search pages, fields, checks and shortcuts</span>
              <kbd>/</kbd>
            </button>
            <ul className="quick-links" aria-label="Often needed">
              {QUICK_LINKS.map(([name, path]) => (
                <li key={path}>
                  <a href={href(path)}>{name}</a>
                </li>
              ))}
            </ul>
          </div>
          <Start pages={pages} />
          <Goals pages={pages} />
          <AppMap pages={pages} />
          <LookUp pages={pages} />
          <AllPages pages={pages} />
        </main>
      </div>
    </Frame>
  )
}

function Start({ pages }: { pages: readonly DocPage[] }) {
  const install = (system: string) =>
    `/docs/start/install-${system.toLowerCase()}/`
  return (
    <section aria-labelledby="start-here" className="front-section">
      <h2 id="start-here">Start here</h2>
      <ol className="path">
        <Step
          name="Download and verify"
          path={VERIFY}
          count={stepsOf(pages, VERIFY)}
          result="A file that comes from the public source code"
        />
        <li>
          <h3>Install</h3>
          <p className="path-systems">
            {SYSTEMS.map((system) => (
              <a
                key={system}
                href={href(install(system))}
                data-system={system.toLowerCase()}
              >
                {system}
              </a>
            ))}
          </p>
          <p className="path-result">Rawbyte is open on your screen</p>
          <p className="path-count">
            {stepsOf(pages, install("Windows"))} steps
          </p>
        </li>
        <Step
          name="Set up HTTPS capture"
          path={CERTIFICATE}
          count={stepsOf(pages, CERTIFICATE)}
          result="Your first request is in Traffic"
        />
        <Step
          name="Run a first test"
          path={FIRST_TEST}
          count={stepsOf(pages, FIRST_TEST)}
          result="A confirmed finding with its report"
        />
      </ol>
    </section>
  )
}

function Step(props: {
  name: string
  path: string
  count: number
  result: string
}) {
  return (
    <li>
      <h3>
        <a href={href(props.path)}>{props.name}</a>
      </h3>
      <p className="path-result">{props.result}</p>
      <p className="path-count">{props.count} steps</p>
    </li>
  )
}

function pageAt(pages: readonly DocPage[], file: string): DocPage {
  const page = pages.find((entry) => entry.file === `${file}.md`)
  if (page === undefined) throw new Error(`there is no page ${file}`)
  return page
}

function Goals({ pages }: { pages: readonly DocPage[] }) {
  return (
    <section aria-labelledby="goals" className="front-section">
      <h2 id="goals">What do you want to do?</h2>
      <div className="goals">
        {GOALS.map(([name, goals]) => (
          <div key={name}>
            <h3>{name}</h3>
            <ul>
              {goals.map(([goal, file]) => (
                <li key={file}>
                  <a href={href(pageAt(pages, file).path)}>
                    {goal}
                    <ArrowRightIcon size={12} aria-hidden="true" />
                  </a>
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>
    </section>
  )
}

function AppMap({ pages }: { pages: readonly DocPage[] }) {
  return (
    <section aria-labelledby="app" className="front-section">
      <h2 id="app">The app, area by area</h2>
      <div className="app-pictures">
        {PICTURES.map(([picture, file, name, text]) => (
          <Figure
            key={picture}
            name={picture}
            className="thumbnail"
            sizes="22rem"
            isPhone
          >
            <a href={href(pageAt(pages, file).path)}>{name}</a> {text}. Sample
            data.
          </Figure>
        ))}
      </div>
      <dl className="app-map">
        {GROUPS.map((group) => (
          <div key={group}>
            <dt>{group}</dt>
            {pages
              .filter((page) => page.group === group)
              .map((page) => (
                <dd key={page.path}>
                  <a href={href(page.path)}>{page.nav}</a>
                </dd>
              ))}
          </div>
        ))}
      </dl>
    </section>
  )
}

function LookUp({ pages }: { pages: readonly DocPage[] }) {
  const shortcuts = rowsOf(pages, SHORTCUTS, [
    "Command palette",
    "Focus the query bar",
    "Send to Replay",
    "Send to Fuzz",
    "Save as evidence",
    "Send",
  ])
  const limits = [
    ...rowsOf(pages, LIMITS, [
      "Requests per second and host",
      "Requests at once and host",
      "Open connections and host",
      "Time to connect to one address",
      "Requests before the plan is checked again",
      "Input or output of one step",
    ]),
  ]
  return (
    <section aria-labelledby="look-up" className="front-section">
      <h2 id="look-up">Look it up</h2>
      <div className="look-up">
        <Extract name="Query fields" path={FIELDS} className="extract-fields">
          <p className="field-list">
            {SAMPLES.fields.map(({ name }) => (
              <a key={name} href={href(`${FIELDS}#row-${name}`)}>
                {name}
              </a>
            ))}
          </p>
          <dl>
            {SAMPLES.queries
              .filter((query) => query.formatted !== undefined)
              .map(({ text }) => (
                <div key={text}>
                  <dt>Example</dt>
                  <dd>
                    <code>{text}</code>
                  </dd>
                </div>
              ))}
          </dl>
          <p>
            <a href={href(LANGUAGE)}>How to write a query</a>
          </p>
        </Extract>
        <Extract name="Shortcuts" path={SHORTCUTS}>
          <dl>
            {shortcuts.map(([action, other, mac]) => (
              <div key={action}>
                <dt>{action}</dt>
                <dd>
                  <kbd className="only-other-system">{other}</kbd>
                  <kbd className="only-mac">{mac}</kbd>
                </dd>
              </div>
            ))}
          </dl>
        </Extract>
        <Extract name="Limits" path={LIMITS}>
          <dl>
            {limits.map(([name, value]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        </Extract>
        <Extract name="Agent permissions in Ask mode" path={PERMISSIONS}>
          <dl>
            {SITUATIONS_SHOWN.map((situation) => {
              const row = SAMPLES.approvals.find(
                (entry) => entry.situation === situation
              )
              if (row === undefined) throw new Error(`no ${situation}`)
              const { text, tone } = APPROVALS[row.ask]
              return (
                <div key={situation}>
                  <dt>{SITUATIONS[situation]}</dt>
                  <dd data-tone={tone}>{text}</dd>
                </div>
              )
            })}
          </dl>
        </Extract>
      </div>
    </section>
  )
}

function Extract(props: {
  name: string
  path: string
  className?: string
  children: ReactNode
}) {
  return (
    <div className={props.className}>
      <h3>
        <a href={href(props.path)}>{props.name}</a>
      </h3>
      {props.children}
    </div>
  )
}

function AllPages({ pages }: { pages: readonly DocPage[] }) {
  return (
    <section aria-labelledby="all-pages" className="front-section all-pages">
      <h2 id="all-pages">All pages</h2>
      {SECTIONS.map((section) => (
        <section key={section} aria-labelledby={section.toLowerCase()}>
          <h3 id={section.toLowerCase()}>{section}</h3>
          <ul>
            {pages
              .filter((page) => page.section === section)
              .map((page) => (
                <li key={page.path}>
                  <a href={href(page.path)}>{page.title}</a>
                </li>
              ))}
          </ul>
        </section>
      ))}
    </section>
  )
}
