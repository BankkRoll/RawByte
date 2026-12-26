import {
  DesktopIcon,
  KeyboardIcon,
  MagnifyingGlassIcon,
  MoonIcon,
  SunIcon,
  WarningIcon,
} from "@phosphor-icons/react/ssr"
import type { ReactNode } from "react"

import { DOWNLOAD_URL, NOTICE, REPOSITORY_URL } from "../../site.config.ts"
import { href } from "../href.ts"
import { BrandMark } from "./brand-mark.tsx"

const THEMES = [
  ["system", "System", DesktopIcon],
  ["light", "Light", SunIcon],
  ["dark", "Dark", MoonIcon],
] as const

/** What the search offers before anything is typed. */
const FIRST_RESULTS = [
  ["Start", "Verify a download", "/docs/start/verify-a-download/"],
  ["Start", "Your first test", "/docs/start/first-test/"],
  ["Workbench", "Traffic", "/docs/workbench/traffic/"],
  ["Reference", "Query fields", "/docs/reference/query-fields/"],
  ["Reference", "Keyboard shortcuts", "/docs/reference/keyboard-shortcuts/"],
  ["Guides", "Troubleshooting", "/docs/guides/troubleshooting/"],
] as const

/** The parts around every page: skip link, notice, header, footer and search. */
export function Frame(props: {
  /** Whether the page belongs to the documentation, which the header then marks. */
  isDocs?: boolean
  children: ReactNode
}) {
  return (
    <>
      <a className="skip" href="#main-content">
        Skip to content
      </a>
      <Notice />
      <div className="frame">
        <Header isDocs={props.isDocs === true} />
        {props.children}
        <Footer />
      </div>
      <SearchDialog />
    </>
  )
}

function Notice() {
  if (NOTICE === null) return null
  return (
    <aside className="notice" aria-label="Project status">
      <WarningIcon size={14} aria-hidden="true" />
      <p>{NOTICE}</p>
    </aside>
  )
}

function Header({ isDocs }: { isDocs: boolean }) {
  return (
    <header className="header">
      <a className="brand" href={href("/")}>
        <BrandMark />
        Rawbyte
      </a>
      <nav aria-label="Main">
        <a
          href={href("/docs/")}
          {...(isDocs ? { "aria-current": "true" } : {})}
        >
          Docs
        </a>
        <a href={DOWNLOAD_URL}>Download</a>
        <a href={REPOSITORY_URL}>Source</a>
      </nav>
      <button
        type="button"
        className="search-button needs-script"
        data-open-search
        aria-label="Search the documentation"
        aria-keyshortcuts="Control+K Meta+K /"
      >
        <MagnifyingGlassIcon size={14} aria-hidden="true" />
        <span>Search</span>
        <kbd>/</kbd>
      </button>
    </header>
  )
}

function Footer() {
  return (
    <footer className="footer">
      <nav aria-label="Footer">
        <a href={REPOSITORY_URL}>Source on GitHub</a>
        <a href={href("/docs/project/contributing/")}>Contributing</a>
        <a href={href("/docs/project/security/")}>Report a vulnerability</a>
        <a href={href("/docs/project/licenses/")}>Licenses</a>
        <a href={href("/privacy/")}>Privacy policy</a>
        <a href={href("/terms/")}>Terms of service</a>
      </nav>
      <p>
        AGPL-3.0-or-later. This site has no analytics and no cookies, and loads
        nothing from other hosts.
      </p>
      <div className="footer-tools needs-script">
        <button
          type="button"
          className="footer-keys"
          data-open-keys
          aria-keyshortcuts="?"
        >
          <KeyboardIcon size={14} aria-hidden="true" />
          Keyboard
        </button>
        <fieldset className="theme">
          <legend className="hidden-label">Theme</legend>
          {THEMES.map(([value, label, Icon]) => (
            <label key={value}>
              <input type="radio" name="theme" value={value} />
              <Icon size={14} aria-hidden="true" />
              {label}
            </label>
          ))}
        </fieldset>
      </div>
    </footer>
  )
}

function SearchDialog() {
  return (
    <dialog
      id="site-search"
      aria-label="Search the documentation"
      data-index={href("/search.json")}
      data-base={href("/")}
    >
      <div className="search-field">
        <MagnifyingGlassIcon size={16} aria-hidden="true" />
        <input
          type="text"
          role="combobox"
          aria-label="Search the documentation"
          aria-expanded="false"
          aria-controls="site-search-results"
          aria-autocomplete="list"
          autoComplete="off"
          spellCheck={false}
          placeholder="Search the documentation"
        />
        <button type="button" data-close-search>
          Close
        </button>
      </div>
      <p className="search-state" role="status">
        Type a word, or choose one of these.
      </p>
      <div id="site-search-results" role="listbox" aria-label="Results">
        {FIRST_RESULTS.map(([section, title, path], index) => (
          <a
            key={path}
            id={`site-search-result-${index}`}
            role="option"
            aria-selected="false"
            tabIndex={-1}
            href={href(path)}
          >
            <div className="result-place">{section}</div>
            <div className="result-title">{title}</div>
          </a>
        ))}
      </div>
    </dialog>
  )
}
