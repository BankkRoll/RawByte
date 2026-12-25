import * as React from "react"

import type { RemovalSource } from "./source"

/** Gives the settings what removes data, or null while nothing can. */
export const RemovalContext = React.createContext<RemovalSource | null>(null)
