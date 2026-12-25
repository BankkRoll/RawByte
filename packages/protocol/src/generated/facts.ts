// Generated from the engine's Rust definitions. Do not edit it: the next run replaces it.

import type { CommandFacts } from "../schema.ts"
import type { Commands } from "./types.ts"

/** The fixed facts about every command. */
// prettier-ignore
export const facts: Readonly<Record<keyof Commands, CommandFacts>> = {
  "activity.search": {"class":"read","output":"ActivitySearchOutput","personOnly":false,"place":"either","risk":"passive","summary":"Search the record of actions.","undo":{"kind":"not_needed"}},
  "approval.answer": {"class":"sensitive","output":"ApprovalAnswerOutput","personOnly":true,"place":"either","risk":"passive","summary":"Allow or refuse an action that waits for an answer.","undo":{"kind":"impossible","reason":"An action that was allowed may already have happened."}},
  "approval.list": {"class":"read","output":"ApprovalListOutput","personOnly":true,"place":"either","risk":"passive","summary":"List actions that wait for an answer.","undo":{"kind":"not_needed"}},
  "engine.quit": {"class":"write","output":"EngineQuitOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Stop everything and close the engine.","undo":{"kind":"impossible","reason":"Running work ends. Starting Rawbyte again starts a new engine."}},
  "engine.status": {"class":"read","output":"EngineStatusOutput","personOnly":false,"place":"either","risk":"passive","summary":"Show whether traffic is stopped and which project is open.","undo":{"kind":"not_needed"}},
  "evidence.pin": {"class":"write","output":"EvidencePinOutput","personOnly":false,"place":"project","risk":"passive","summary":"Keep an exchange as evidence.","undo":{"kind":"supported"}},
  "evidence.unpin": {"class":"write","output":"EvidenceUnpinOutput","personOnly":false,"place":"project","risk":"passive","summary":"Stop keeping an exchange as evidence.","undo":{"kind":"impossible","reason":"Pinning the exchange again creates new evidence."}},
  "history.redo": {"class":"write","output":"HistoryRedoOutput","personOnly":false,"place":"either","risk":"passive","summary":"Repeats the last local change that was undone, or a named one.","undo":{"kind":"reverses"}},
  "history.undo": {"class":"write","output":"HistoryUndoOutput","personOnly":false,"place":"either","risk":"passive","summary":"Reverses the last local change, or a named one.","undo":{"kind":"reverses"}},
  "job.cancel": {"class":"write","output":"JobCancelOutput","personOnly":false,"place":"either","risk":"passive","summary":"Stop a running command.","undo":{"kind":"impossible","reason":"Start the command again instead."}},
  "job.list": {"class":"read","output":"JobListOutput","personOnly":false,"place":"either","risk":"passive","summary":"List running commands.","undo":{"kind":"not_needed"}},
  "project.archive": {"class":"write","output":"ProjectArchiveOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Put a closed project away.","undo":{"kind":"supported"}},
  "project.close": {"class":"write","output":"ProjectCloseOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Stop the work in a project and close it.","undo":{"kind":"impossible","reason":"Its running work ends and its undo steps are forgotten."}},
  "project.create": {"class":"write","output":"ProjectCreateOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Create an empty project.","undo":{"kind":"impossible","reason":"Delete the project instead."}},
  "project.delete": {"class":"write","output":"ProjectDeleteOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Move a closed project to the deleted projects.","undo":{"kind":"supported"}},
  "project.delete_forever": {"class":"destructive","output":"ProjectDeleteForeverOutput","personOnly":true,"place":"installation","risk":"high","summary":"Remove a deleted project from the disk.","undo":{"kind":"impossible","reason":"The change is permanent."}},
  "project.duplicate": {"class":"write","output":"ProjectDuplicateOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Copy a project with its confirmed scope.","undo":{"kind":"impossible","reason":"Delete the copy instead."}},
  "project.list": {"class":"read","output":"ProjectListOutput","personOnly":true,"place":"installation","risk":"passive","summary":"List projects.","undo":{"kind":"not_needed"}},
  "project.open": {"class":"write","output":"ProjectOpenOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Open a project and enforce its confirmed scope.","undo":{"kind":"impossible","reason":"Close the project instead."}},
  "project.rename": {"class":"write","output":"ProjectRenameOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Rename a project.","undo":{"kind":"supported"}},
  "project.restore": {"class":"write","output":"ProjectRestoreOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Bring a deleted project back.","undo":{"kind":"supported"}},
  "project.status": {"class":"read","output":"ProjectStatusOutput","personOnly":false,"place":"project","risk":"passive","summary":"Show the state of the open project.","undo":{"kind":"not_needed"}},
  "project.unarchive": {"class":"write","output":"ProjectUnarchiveOutput","personOnly":true,"place":"installation","risk":"passive","summary":"Make an archived project usable again.","undo":{"kind":"supported"}},
  "query.check": {"class":"read","output":"QueryCheckOutput","personOnly":false,"place":"either","risk":"passive","summary":"Check a traffic query and explain its mistakes.","undo":{"kind":"not_needed"}},
  "query.complete": {"class":"read","output":"QueryCompleteOutput","personOnly":false,"place":"either","risk":"passive","summary":"Suggest how to continue a traffic query.","undo":{"kind":"not_needed"}},
  "scope.explain": {"class":"read","output":"ScopeExplainOutput","personOnly":false,"place":"project","risk":"passive","summary":"Show whether a request would be allowed, and by which rule. It sends nothing.","undo":{"kind":"not_needed"}},
  "scope.set": {"class":"sensitive","output":"ScopeSetOutput","personOnly":true,"place":"project","risk":"passive","summary":"Replace the scope of the project.","undo":{"kind":"impossible","reason":"Confirm the old scope again instead."}},
  "scope.set_limits": {"class":"sensitive","output":"ScopeSetLimitsOutput","personOnly":true,"place":"project","risk":"passive","summary":"Change how fast targets may be contacted.","undo":{"kind":"impossible","reason":"Set the old limits again instead."}},
  "scope.show": {"class":"read","output":"ScopeShowOutput","personOnly":false,"place":"project","risk":"passive","summary":"Show the confirmed scope and limits.","undo":{"kind":"not_needed"}},
  "traffic.annotate": {"class":"write","output":"TrafficAnnotateOutput","personOnly":false,"place":"project","risk":"passive","summary":"Change tags, notes and the color of exchanges.","undo":{"kind":"supported"}},
  "traffic.get": {"class":"read","output":"TrafficGetOutput","personOnly":false,"place":"project","risk":"passive","summary":"Read one exchange and part of a body.","undo":{"kind":"not_needed"}},
  "traffic.resume": {"class":"sensitive","output":"TrafficResumeOutput","personOnly":true,"place":"either","risk":"passive","summary":"Allow target traffic within scope again.","undo":{"kind":"impossible","reason":"Traffic that was sent cannot be taken back. You can stop it again."}},
  "traffic.search": {"class":"read","output":"TrafficSearchOutput","personOnly":false,"place":"project","risk":"passive","summary":"Search stored traffic with the query language.","undo":{"kind":"not_needed"}},
  "traffic.stop": {"class":"write","output":"TrafficStopOutput","personOnly":false,"place":"either","risk":"passive","summary":"Stop all target traffic now.","undo":{"kind":"impossible","reason":"Closed connections stay closed. A person can resume traffic."}},
  "transform.list": {"class":"read","output":"TransformListOutput","personOnly":false,"place":"either","risk":"passive","summary":"List every transform with its parameters.","undo":{"kind":"not_needed"}},
  "transform.run": {"class":"read","output":"TransformRunOutput","personOnly":false,"place":"either","risk":"passive","summary":"Run content through one or more transforms.","undo":{"kind":"not_needed"}},
  "transform.suggest": {"class":"read","output":"TransformSuggestOutput","personOnly":false,"place":"either","risk":"passive","summary":"Suggest transforms that can decode content.","undo":{"kind":"not_needed"}},
}
