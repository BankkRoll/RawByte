import * as React from "react"
import { createRoot } from "react-dom/client"
import "@rawbyte/ui/globals.css"

import { App } from "@/app"
import { engine } from "@/engine/client"
import { AppearanceProvider } from "@/settings/appearance-context"
import { WelcomeGate } from "@/welcome/welcome-gate"

/** The app with an engine. The browser preview has none. */
const EngineApp = engine && lazyEngineApp()

function lazyEngineApp() {
  // Loading starts at once, so that it is there when the first start is over or already was.
  const loading = import("@/engine/engine-app")
  return React.lazy(async () => ({ default: (await loading).EngineApp }))
}

/** Shows every component and state. Release builds do not contain it. */
const Gallery =
  import.meta.env.MODE === "production"
    ? null
    : React.lazy(() => import("@/gallery/gallery"))

/** The whole app with made-up traffic. Release builds do not contain it either. */
const LabApp =
  import.meta.env.MODE === "production"
    ? null
    : React.lazy(() => import("@/gallery/lab-app"))

/** Picks what the address asks for. */
function Root() {
  const { hash } = window.location
  if (Gallery && hash.startsWith("#gallery")) return <Gallery />
  if (LabApp && hash.startsWith("#lab")) return <LabApp />
  return (
    <WelcomeGate>
      {(destination) => {
        const startIn = destination === "ai_settings" ? "ai" : undefined
        return engine && EngineApp ? (
          <EngineApp client={engine} startIn={startIn} />
        ) : (
          <App startIn={startIn} />
        )
      }}
    </WelcomeGate>
  )
}

// A file or link dropped outside a drop target must not replace the page.
for (const type of ["dragover", "drop"]) {
  window.addEventListener(type, (event) => event.preventDefault())
}

const container = document.getElementById("root")
if (!container) throw new Error("index.html has no root element")

createRoot(container).render(
  <React.StrictMode>
    <AppearanceProvider>
      <React.Suspense>
        <Root />
      </React.Suspense>
    </AppearanceProvider>
  </React.StrictMode>
)
