import * as React from "react"
import type { Client } from "@rawbyte/protocol"

import { App } from "@/app"
import { engineDecoder } from "@/decoder/engine-source"
import { PermissionsContext } from "@/permissions/permissions-context"
import { ProjectsProvider, useProjects } from "@/projects/projects-context"
import { RemovalContext } from "@/removal/removal-context"
import { engineReplay } from "@/replay/engine-source"

import { createApprovalSource } from "./approval-source"
import { createCaptureSource } from "./capture-source"
import { createPermissionsSource } from "./permissions-source"
import { ProjectClient } from "./project-client"
import { createProjectsSource } from "./projects-source"
import { createQuestionsSource } from "./questions-source"
import { createRemovalSource } from "./removal-source"
import { createTrafficSource } from "./traffic-source"

type AppProps = Pick<React.ComponentProps<typeof App>, "startIn">

/** The app with everything that the engine provides. */
export function EngineApp({ client, ...props }: { client: Client } & AppProps) {
  const [sources] = React.useState(() => ({
    projects: createProjectsSource(client),
    removal: createRemovalSource(client),
  }))
  return (
    <RemovalContext value={sources.removal}>
      <ProjectsProvider source={sources.projects}>
        <OpenProjectApp client={client} {...props} />
      </ProjectsProvider>
    </RemovalContext>
  )
}

/** Gives the screens the data of the open project, and nothing while none is open. */
function OpenProjectApp({ client, ...props }: { client: Client } & AppProps) {
  const projects = useProjects()
  const store = projects?.store
  const id = projects?.state.open?.id
  const sources = React.useMemo(() => {
    if (!store || id === undefined) return null
    const caller = new ProjectClient(client, store, id)
    return {
      decoder: engineDecoder(caller, id),
      replay: engineReplay(caller, id, createApprovalSource(caller, id)),
      traffic: createTrafficSource(caller, id),
      capture: createCaptureSource(caller, id),
      permissions: createPermissionsSource(caller, id),
      questions: createQuestionsSource(caller, id),
    }
  }, [client, store, id])
  // Transforms need no project. The work of one never stays for the next, because each has its own
  // source.
  const decoder = React.useMemo(() => engineDecoder(client), [client])
  return (
    <PermissionsContext value={sources?.permissions ?? null}>
      <App
        traffic={sources?.traffic ?? null}
        capture={sources?.capture ?? null}
        questions={sources?.questions ?? null}
        replay={sources?.replay ?? null}
        decoder={sources?.decoder ?? decoder}
        {...props}
      />
    </PermissionsContext>
  )
}
