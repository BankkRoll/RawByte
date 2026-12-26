import * as React from "react"
import { createRoot } from "react-dom/client"
import "@rawbyte/ui/globals.css"

import { App } from "@/app"
import { engineDecoder } from "@/decoder/engine-source"
import { engine } from "@/engine/client"
import { createRemovalSource } from "@/engine/removal-source"
import { RemovalContext } from "@/removal/removal-context"
import { AppearanceProvider } from "@/settings/appearance-context"
import { WelcomeGate } from "@/welcome/welcome-gate"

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

const decoder = engine && engineDecoder(engine)
const removal = engine && createRemovalSource(engine)

/** Picks what the address asks for. */
function Root() {
  const { hash } = window.location
  if (Gallery && hash.startsWith("#gallery")) return <Gallery />
  if (LabApp && hash.startsWith("#lab")) return <LabApp />
  return (
    <RemovalContext value={removal}>
      <WelcomeGate>
        {(destination) => (
          <App
            decoder={decoder}
            startIn={destination === "ai_settings" ? "ai" : undefined}
          />
        )}
      </WelcomeGate>
    </RemovalContext>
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
