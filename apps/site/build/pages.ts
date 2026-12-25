import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { pathToFileURL } from "node:url"
import type { Manifest, Plugin } from "vite"

import type { OutputFile, SiteAssets } from "../src/render.tsx"

const STYLES = "src/styles/site.css"
const SCRIPT = "src/scripts/site.ts"
const RENDER = "src/render.tsx"
const FONT = /geist-mono-latin-wght-normal.*\.woff2$/
/** Inside `node_modules`, because only the build uses it. */
const RENDERER_FOLDER = "node_modules/.rawbyte-site"

type Renderer = typeof import("../src/render.tsx")

/** Renders every page to a file during the build, and on request during development. */
export function pages(root: string): Plugin {
  return {
    name: "rawbyte:pages",
    config: () => ({
      appType: "mpa",
      environments: {
        client: {
          build: {
            manifest: true,
            rolldownOptions: { input: [STYLES, SCRIPT] },
          },
        },
        renderer: {
          consumer: "server",
          build: {
            ssr: RENDER,
            outDir: RENDERER_FOLDER,
            copyPublicDir: false,
            rolldownOptions: { output: { entryFileNames: "render.js" } },
          },
        },
      },
      builder: {
        async buildApp(builder) {
          const { client, renderer } = builder.environments
          if (client === undefined || renderer === undefined) {
            throw new Error("the build has no environments")
          }
          await builder.build(client)
          await builder.build(renderer)
          await writePages(root, builder.config.base)
        },
      },
    }),
    configureServer(server) {
      return () => {
        server.middlewares.use((request, response, next) => {
          const url = new URL(request.originalUrl ?? "/", "http://localhost")
          const path = url.pathname.slice(server.config.base.length - 1)
          const render = async () => {
            const renderer = (await server.ssrLoadModule(
              `/${RENDER}`
            )) as Renderer
            const files = await renderer.renderSite(null)
            const name = path.endsWith("/") ? `${path}index.html` : path
            const file =
              files.find((entry) => `/${entry.path}` === name) ??
              files.find((entry) => entry.path === "404.html")
            response.setHeader("Content-Type", contentType(name))
            response.end(file?.contents)
          }
          render().catch(next)
        })
      }
    },
  }
}

function contentType(name: string): string {
  if (name.endsWith(".json")) return "application/json"
  if (name.endsWith(".xml")) return "application/xml"
  if (name.endsWith(".txt")) return "text/plain"
  return "text/html; charset=utf-8"
}

async function writePages(root: string, base: string): Promise<void> {
  const output = join(root, "dist")
  const manifestFolder = join(output, ".vite")
  const manifest = JSON.parse(
    readFileSync(join(manifestFolder, "manifest.json"), "utf8")
  ) as Manifest
  rmSync(manifestFolder, { recursive: true })
  const file = (name: string) => {
    const entry = manifest[name]
    if (entry === undefined) throw new Error(`${name} was not built`)
    return base + entry.file
  }
  const font = manifest[STYLES]?.assets?.find((asset) => FONT.test(asset))
  if (font === undefined) throw new Error("the font was not built")
  const assets: SiteAssets = {
    styles: file(STYLES),
    script: file(SCRIPT),
    font: base + font,
  }

  const renderer = (await import(
    pathToFileURL(join(root, RENDERER_FOLDER, "render.js")).href
  )) as Renderer
  const files: OutputFile[] = await renderer.renderSite(assets)
  for (const { path, contents } of files) {
    const target = join(output, path)
    mkdirSync(dirname(target), { recursive: true })
    writeFileSync(target, contents)
  }
}
