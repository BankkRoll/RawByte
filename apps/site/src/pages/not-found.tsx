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
          It may have moved. The <a href={href("/docs/")}>documentation</a>{" "}
          lists every page, and the <a href={href("/")}>start page</a> explains
          what Rawbyte is.
        </p>
      </main>
    </Frame>
  )
}
