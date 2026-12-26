import { fill } from "./fill.ts"

/** English text about projects. */
const projectText = {
  "view.present": "Projects",
  "view.archived": "Archived",
  "view.deleted": "Deleted",
  "views.label": "Which projects to show",
  "search.label": "Search projects",
  "search.none": "No project has this in its name.",

  "empty.present": "No projects yet",
  "empty.presentText":
    "A project holds the requests, notes and scope of one test. It stays on this computer.",
  "empty.archived": "Nothing is archived.",
  "empty.deleted": "Nothing is deleted.",

  "row.open": "Open now",
  "row.unusable": "Cannot be used",

  "do.open": "Open",
  "do.close": "Close",
  "do.rename": "Rename",
  "do.duplicate": "Duplicate",
  "do.archive": "Archive",
  "do.unarchive": "Unarchive",
  "do.remove": "Delete",
  "do.restore": "Restore",
  "do.named": "{action}: {name}",

  "details.none": "Select a project to see more about it.",
  "details.created": "Created",
  "details.archived": "Archived",
  "details.requests": "Requests",
  "details.traffic": "Traffic to targets",
  "details.trafficStopped": "Stopped",
  "details.trafficAllowed": "Allowed within the scope",
  "details.record": "Activity record",
  "details.recordChecking": "Being checked",
  "details.recordIntact": "Complete",
  "details.recordAltered": "Changed or shortened outside Rawbyte",
  "details.recordUnreadable": "Cannot be read to its end",
  "details.failed": "More about this project could not be read. {reason}",
  "details.folder": "Folder",
  "details.closes": "Archiving or deleting it closes it first.",
  "details.gone":
    "The folder of this project is gone, so nothing new can be saved. Close the project. If the folder was moved, put it back and open the project again.",

  "erase.title": "Delete for good",
  "erase.text":
    "This removes the project from the disk, with all of its requests, evidence and activity. Type its name to go on.",
  "erase.name": "Name of the project",
  "erase.button": "Delete for good",
  "erase.denied": "Nothing was deleted, because you did not agree.",
  "erase.failed": "Nothing was deleted. {reason}",

  "form.name": "Name",
  "form.missing": "Enter a name.",
  "form.cancel": "Cancel",
  "new.title": "New project",
  "new.text": "It opens at once. Nothing can be sent before you set a scope.",
  "new.closes": "The project {name} is closed first.",
  "new.button": "Create project",
  "rename.title": "Rename the project",
  "rename.text": "Its folder keeps the old name.",
  "rename.button": "Rename",
  "duplicate.title": "Duplicate the project",
  "duplicate.text":
    "The copy gets all requests, notes and the scope. A large project takes a while.",
  "duplicate.button": "Duplicate",
  "duplicate.name": "{name} (copy)",
  "form.failed": "{reason} {next}",

  "work.create": "Creating {name}",
  "work.open": "Opening {name}",
  "work.close": "Closing {name}",
  "work.rename": "Renaming the project to {name}",
  "work.duplicate": "Copying the project to {name}",
  "work.archive": "Archiving {name}",
  "work.unarchive": "Unarchiving {name}",
  "work.remove": "Deleting {name}",
  "work.restore": "Restoring {name}",
  "work.erase": "Deleting {name} for good",

  "done.create": "Created {name}.",
  "done.open": "Opened {name}.",
  "done.close": "Closed {name}.",
  "done.rename": "The project is now called {name}.",
  "done.duplicate": "Created the copy {name}.",
  "done.archive": "Archived {name}. It is listed under Archived.",
  "done.unarchive": "{name} can be opened again.",
  "done.remove": "Deleted {name}. It can be restored under Deleted.",
  "done.restore": "Restored {name}.",
  "done.erase": "Deleted {name} for good.",

  "failed.create": "{name} was not created",
  "failed.open": "{name} was not opened",
  "failed.close": "{name} was not closed cleanly",
  "failed.rename": "The project was not renamed",
  "failed.duplicate": "The project was not copied",
  "failed.archive": "{name} was not archived",
  "failed.unarchive": "{name} was not unarchived",
  "failed.remove": "{name} was not deleted",
  "failed.restore": "{name} was not restored",
  "failed.erase": "{name} was not deleted for good",
  "notice.label": "About the project",
  "notice.warning": "About {name}",
  "notice.lost": "{name} is not open any more",
  "notice.lostText": "Rawbyte closed it. Open it again to go on.",
  "notice.dismiss": "Dismiss",

  "state.offline": "The engine is not connected",
  "state.offlineText":
    "Projects cannot be read or changed until it is. Restart Rawbyte if this stays.",
  "state.failed": "The projects could not be read",
  "state.connecting": "the projects",
  "state.tryAgain": "Try again",

  "none.title": "No project is open",
  "none.text": "Create or open a project to work with its requests.",

  "off.busy": "Wait until the current change to a project has ended.",
  "off.noneOpen": "No project is open.",
  "off.import": "Rawbyte cannot import projects yet.",
  "off.backUp": "Rawbyte cannot back up projects yet.",

  "questions.title": "Waiting for you: {count}",
} as const

/** Names one text about projects. */
export type ProjectTextKey = keyof typeof projectText

/**
 * Returns text about projects.
 *
 * @example j("done.open", { name: "Shop" })
 */
export function j(
  key: ProjectTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return fill(projectText[key], values)
}
