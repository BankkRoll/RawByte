import { CommandButton } from "@/actions/command-button"
import { j } from "@/messages/projects"
import { EmptyState } from "@/states/screen-states"

/** Stands where the data of a project would be, while none is open. */
export function NoProject() {
  return (
    <EmptyState
      title={j("none.title")}
      description={j("none.text")}
      action={
        <>
          <CommandButton action="project.new" variant="outline" />
          <CommandButton action="project.open" variant="outline" />
        </>
      }
    />
  )
}
