import { SAMPLES, type Approval } from "../data/samples.ts"

/** Name of each row of the table. */
export const SITUATIONS: Record<string, string> = {
  read_project: "Read project data",
  ask_person: "Ask you a question",
  stop_own_job: "Stop its own job",
  change_local: "Change notes or tags, with undo",
  change_local_for_good: "Change local data without undo",
  send_read: "Send a read request in scope",
  send_change: "Send a request that changes state",
  other_identity: "Use another identity",
  high_risk: "Run a high-risk check",
  denial_of_service: "Test for denial of service",
  out_of_scope: "Send out of scope",
  reveal_secret: "Reveal a secret",
  change_controls: "Change scope, limits or permissions",
  delete_for_good: "Delete data for good",
  answer_person: "Answer a confirmation or question",
}

/** Words and color of each entry. */
export const APPROVALS: Record<Approval, { text: string; tone: string }> = {
  allow: { text: "Allowed", tone: "allow" },
  ask: { text: "Asks you", tone: "ask" },
  within_budget: { text: "Within budget", tone: "plan" },
  in_plan: { text: "If in the plan", tone: "plan" },
  identity_in_plan: { text: "If in the plan", tone: "plan" },
  blocked: { text: "Blocked", tone: "block" },
  blocked_by_default: { text: "Off by default", tone: "block" },
  person_only: { text: "You only", tone: "block" },
  confirm_own: { text: "Asks you", tone: "ask" },
}

const MODES = [
  ["watch", "Watch"],
  ["ask", "Ask"],
  ["auto_in_scope", "Auto in scope"],
] as const

/** The approval table that the command layer uses, row by row. */
export function Approvals() {
  return (
    <div
      className="table-box approvals"
      role="region"
      aria-label="Who may do what"
      tabIndex={0}
    >
      {/* The roles keep it a table for screen readers when a phone shows it as blocks. */}
      <table role="table">
        <thead role="rowgroup">
          <tr role="row">
            <th role="columnheader" scope="col" rowSpan={2}>
              Action
            </th>
            <th role="columnheader" scope="col" rowSpan={2}>
              You
            </th>
            <th role="columnheader" scope="colgroup" colSpan={MODES.length}>
              An agent, by the mode you choose
            </th>
          </tr>
          <tr role="row">
            {MODES.map(([key, label]) => (
              <th key={key} role="columnheader" scope="col">
                {label}
              </th>
            ))}
          </tr>
        </thead>
        <tbody role="rowgroup">
          {SAMPLES.approvals.map((row) => (
            <tr key={row.situation} role="row">
              <th role="rowheader" scope="row">
                {SITUATIONS[row.situation] ?? row.situation}
              </th>
              <Cell label="You" approval={row.person} />
              {MODES.map(([key, label]) => (
                <Cell key={key} label={label} approval={row[key]} />
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function Cell({ label, approval }: { label: string; approval: Approval }) {
  const { text, tone } = APPROVALS[approval]
  return (
    <td role="cell" data-label={label} data-tone={tone}>
      {text}
    </td>
  )
}
