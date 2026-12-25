import * as React from "react"

import type { PermissionsSource } from "./source"

/** Gives the settings the permissions of the engine, or null while there is none. */
export const PermissionsContext = React.createContext<PermissionsSource | null>(
  null
)
