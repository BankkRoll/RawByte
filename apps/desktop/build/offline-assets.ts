import type { Plugin } from "vite"

/**
 * Addresses that libraries contain as plain text. Nothing loads them: they are XML namespaces and
 * links inside error messages and license notices.
 */
const INERT_HOSTS: ReadonlySet<string> = new Set([
  "www.w3.org",
  "tailwindcss.com",
  "react.dev",
  "reactjs.org",
  "base-ui.com",
  "radix-ui.com",
  "redux.js.org",
  "redux-toolkit.js.org",
  "bit.ly",
  "github.com",
  // The website of Rawbyte. Its pages open in the browser of the system.
  "bankkroll.github.io",
])

/**
 * Finds hosts in built files that the interface has no reason to name.
 *
 * @param text The content of one script, stylesheet or page.
 * @returns Each unexpected host once.
 */
export function findRemoteHosts(text: string): string[] {
  const hosts = [
    ...text.matchAll(/(?:https?|wss?):\/\/([a-z0-9][a-z0-9.-]*)/gi),
  ].map((match) => (match[1] ?? "").toLowerCase())
  const loads = [
    ...text.matchAll(/(?:url\(\s*["']?|(?:src|href)=["'])\/\/([a-z0-9.-]+)/gi),
  ].map((match) => (match[1] ?? "").toLowerCase())
  return [...new Set([...hosts, ...loads])].filter(
    (host) => !INERT_HOSTS.has(host)
  )
}

/** Fails the build when an output file names a remote host that is not known to be inert. */
export function offlineAssets(): Plugin {
  return {
    name: "rawbyte:offline-assets",
    apply: "build",
    generateBundle(_options, bundle) {
      const problems = Object.values(bundle).flatMap((file) => {
        const text = file.type === "chunk" ? file.code : file.source
        if (typeof text !== "string") return []
        return findRemoteHosts(text).map((host) => `${file.fileName}: ${host}`)
      })
      if (problems.length > 0) {
        this.error(`remote addresses in the build:\n  ${problems.join("\n  ")}`)
      }
    },
  }
}
