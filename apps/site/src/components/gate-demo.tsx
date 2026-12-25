import {
  SAMPLES,
  type GateCheck,
  type GateRequest,
  type Outcome,
} from "../data/samples.ts"

const STEPS: Record<string, string> = {
  stop_switch: "Stop switch",
  expiry: "End date",
  testing_hours: "Testing hours",
  exclusions: "Exclusions",
  inclusions: "Inclusions",
  test_kind: "Kind of test",
  limits: "Rate and budget",
  lookup: "Name lookup",
  address: "Address",
}

const OUTCOMES: Record<Outcome, string> = {
  passed: "Passed",
  blocked: "Blocked",
  not_checked: "Not run",
}

/** What the visitor reads about each case. The checks themselves come from the gate. */
const CASES = [
  {
    id: "allowed",
    label: "In scope",
    result:
      "Every check passed, so the gate would connect, and only to the address it checked.",
  },
  {
    id: "excluded",
    label: "Excluded path",
    result:
      "Nothing is sent. %61 is the letter a in URL encoding, so this is the excluded path. Exclusions always win.",
  },
  {
    id: "metadata",
    label: "Cloud metadata",
    result:
      "Nothing is sent. The name is in scope, but it points to the address where cloud servers hand out credentials.",
  },
  {
    id: "redirect",
    label: "Redirect out of scope",
    result:
      "The redirect is not followed. It counts as a new request, and nothing is sent to the second host.",
  },
  {
    id: "stopped",
    label: "Traffic stopped",
    result:
      "Nothing is sent, even to a target in scope. An agent may ask to resume, and only a person can allow it.",
  },
] as const

/**
 * One request at a time, with every check of the gate.
 *
 * It is a group of radio buttons and a stylesheet, so it works without scripts.
 */
export function GateDemo() {
  const { include, exclude } = SAMPLES.gate
  return (
    <div className="gate">
      <fieldset className="gate-cases">
        <legend>Request</legend>
        {CASES.map(({ id, label }) => (
          <label key={id}>
            <input
              type="radio"
              name="gate-case"
              value={id}
              defaultChecked={id === "excluded"}
            />
            <span className="gate-case-label">{label}</span>
            <span className="gate-case-url">{shortUrl(findRequest(id))}</span>
          </label>
        ))}
      </fieldset>
      <div className="gate-scope">
        <h3>Scope</h3>
        <dl>
          <dt>Include</dt>
          {include.map((rule) => (
            <dd key={rule}>{rule}</dd>
          ))}
          <dt>Exclude</dt>
          {exclude.map((rule) => (
            <dd key={rule}>{rule}</dd>
          ))}
        </dl>
      </div>
      {CASES.map(({ id, result }) => (
        <GateCase key={id} id={id} result={result} />
      ))}
    </div>
  )
}

function findCase(id: string) {
  const found = SAMPLES.gate.cases.find((entry) => entry.id === id)
  if (found === undefined) throw new Error(`no sample for ${id}`)
  return found
}

function findRequest(id: string): GateRequest {
  const request = findCase(id).requests.at(-1)
  if (request === undefined) throw new Error(`the sample ${id} is empty`)
  return request
}

const shortUrl = ({ url }: GateRequest) => url.replace("https://", "")

function GateCase({ id, result }: { id: string; result: string }) {
  const { requests } = findCase(id)
  const request = findRequest(id)
  const { verdict, checks } = request.explanation
  const first = requests.length > 1 ? requests[0] : undefined
  return (
    <section className="gate-result" data-case={id}>
      <h3>
        <span className="method">GET</span> {request.url}
      </h3>
      {first && (
        <p className="gate-hop">
          <span>302</span> from {shortUrl(first)}, which the gate{" "}
          {first.explanation.verdict}
        </p>
      )}
      <ol>
        {checks.map((check) => (
          <Check key={check.step} check={check} />
        ))}
      </ol>
      <div className="gate-verdict" data-verdict={verdict}>
        <strong>{verdict === "allowed" ? "Allowed" : "Blocked"}</strong>
        <p>{result}</p>
      </div>
    </section>
  )
}

/** The gate puts rules in backticks. */
const withCode = (text: string) =>
  text
    .split("`")
    .map((part, index) =>
      index % 2 === 1 ? <code key={index}>{part}</code> : part
    )

function Check({ check }: { check: GateCheck }) {
  const { step, outcome, rule, address, reason } = check
  return (
    <li data-outcome={outcome}>
      <span className="check-name">{STEPS[step] ?? step}</span>
      <span className="check-detail">
        {withCode(reason ?? rule ?? address ?? "")}
      </span>
      <span className="check-outcome">{OUTCOMES[outcome]}</span>
    </li>
  )
}
