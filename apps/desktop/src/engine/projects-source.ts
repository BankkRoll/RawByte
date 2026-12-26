/** The projects, read from the engine and changed there. */
import {
  type CommandName,
  EngineError,
  type Input,
  type Notice,
  type ProjectListOutput,
} from "@rawbyte/protocol"

import {
  ProjectError,
  type ProjectNews,
  type ProjectsSource,
} from "@/projects/source"

import { createApprovalSource } from "./approval-source"
import type { Caller } from "./project-client"

/** Connects the project screens to the engine. */
export function createProjectsSource(client: Caller): ProjectsSource {
  const call = <Name extends CommandName>(
    command: Name,
    input: Input<Name>,
    options?: Parameters<Caller["call"]>[2]
  ) => client.call(command, input, options).catch(translate)

  return {
    approvals: createApprovalSource(client),

    async list() {
      const [present, deleted, status] = await Promise.all([
        call("project.list", {}),
        call("project.list", { deleted: true }),
        call("engine.status", {}),
      ])
      return {
        present: present.data.projects.map(toListed),
        deleted: deleted.data.projects.map(toListed),
        unusable: [...present.data.unusable, ...deleted.data.unusable],
        open: status.data.project,
      }
    },

    async summary(project) {
      const { data } = await call("project.status", {}, { project })
      return {
        exchanges: data.exchanges,
        isStopped: data.stopped,
        record: data.record.state,
      }
    },

    async create(name) {
      return (await call("project.create", { name })).data
    },

    async open(id) {
      return (await call("project.open", { id })).warnings
    },

    async close(id) {
      await call("project.close", { id })
    },

    async rename(id, name) {
      await call("project.rename", { id, name })
    },

    async duplicate(id, name) {
      return (await call("project.duplicate", { id, name })).warnings
    },

    async archive(id) {
      await call("project.archive", { id })
    },

    async unarchive(id) {
      await call("project.unarchive", { id })
    },

    async remove(id) {
      await call("project.delete", { id })
    },

    async restore(id) {
      await call("project.restore", { id })
    },

    async erase({ id, name }, onAsked) {
      await call("project.delete_forever", { id, name }, { onAsked })
    },

    watch(hear) {
      let stop: (() => void) | undefined
      let isOver = false
      client
        .watch((notice) => {
          const news = toNews(notice)
          if (news && !isOver) hear(news)
        })
        .then((end) => {
          stop = end
          if (isOver) end()
        })
        .catch((error: unknown) => {
          if (!isOver) hear({ kind: "offline", reason: String(error) })
        })
      return () => {
        isOver = true
        stop?.()
      }
    },
  }
}

function toNews(notice: Notice): ProjectNews | null {
  if ("state" in notice) {
    const { state } = notice
    if (state.state === "ready") return { kind: "connected" }
    const reason =
      state.state === "failed"
        ? state.reason
        : state.state === "closed"
          ? "The engine was closed."
          : null
    return { kind: "offline", reason }
  }
  if (!("event" in notice)) return null
  const { event } = notice
  const isAboutProjects =
    event.kind === "missed" ||
    (event.kind === "changed" &&
      (event.topic === "projects" || event.topic === "engine"))
  return isAboutProjects ? { kind: "changed" } : null
}

const toListed = ({
  id,
  name,
  created,
  archived,
}: ProjectListOutput["projects"][number]) => ({ id, name, created, archived })

function translate(error: unknown): never {
  if (!(error instanceof EngineError)) throw error
  const { code, reason, next } = error.details
  throw new ProjectError(reason, next, code === "approval_invalid")
}
