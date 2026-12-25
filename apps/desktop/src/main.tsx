import * as React from "react"
import { createRoot } from "react-dom/client"
import "@rawbyte/ui/globals.css"

import { App } from "@/app"
import { AppearanceProvider } from "@/settings/appearance-context"

/** Shows every component and state. Release builds do not contain it. */
const Gallery =
  import.meta.env.MODE === "production"
    ? null
    : React.lazy(() => import("@/gallery/gallery"))

const isGallery =
  Gallery !== null && window.location.hash.startsWith("#gallery")

// A file or link dropped outside a drop target must not replace the page.
for (const type of ["dragover", "drop"]) {
  window.addEventListener(type, (event) => event.preventDefault())
}

const container = document.getElementById("root")
if (!container) throw new Error("index.html has no root element")

createRoot(container).render(
  <React.StrictMode>
    <AppearanceProvider>
      {isGallery ? (
        <React.Suspense>
          <Gallery />
        </React.Suspense>
      ) : (
        <App />
      )}
    </AppearanceProvider>
  </React.StrictMode>
)
