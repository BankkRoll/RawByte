/** The projects, which outlive every screen. */
import * as React from "react"

import type { ProjectsSource } from "./source"
import { ProjectsStore, type ProjectsState } from "./store"

type Projects = {
  store: ProjectsStore
  state: ProjectsState
  /** Whether the search field of the project screen should take the focus once. */
  wantsSearch: boolean
  setWantsSearch: (wantsSearch: boolean) => void
}

const ProjectsContext = React.createContext<Projects | null>(null)

/** Reads the projects, or null where nothing provides any. */
export function useProjects(): Projects | null {
  return React.useContext(ProjectsContext)
}

/** Holds the projects of one source for as long as the window lives. */
export function ProjectsProvider({
  source,
  children,
}: {
  source: ProjectsSource
  children: React.ReactNode
}) {
  const store = React.useMemo(() => new ProjectsStore(source), [source])
  const state = React.useSyncExternalStore(store.subscribe, store.get)
  const [wantsSearch, setWantsSearch] = React.useState(false)
  React.useEffect(() => {
    store.start()
    return () => store.dispose()
  }, [store])
  const value = React.useMemo(
    () => ({ store, state, wantsSearch, setWantsSearch }),
    [store, state, wantsSearch]
  )
  return <ProjectsContext value={value}>{children}</ProjectsContext>
}
