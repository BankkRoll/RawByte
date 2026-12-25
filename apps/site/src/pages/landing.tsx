import type { ReactNode } from "react"

import { Approvals } from "../components/approvals.tsx"
import { Frame } from "../components/frame.tsx"
import { GateDemo } from "../components/gate-demo.tsx"
import { Queries, Transforms } from "../components/language-samples.tsx"
import { SAMPLES } from "../data/samples.ts"
import { SCREENSHOT } from "../data/screenshot.ts"
import { href } from "../href.ts"
import { DOWNLOAD_URL } from "../../site.config.ts"

const AREAS = [
  [
    "Scope",
    "workbench/scope",
    "Lists what may receive traffic, with limits, testing hours and an end date.",
  ],
  [
    "Traffic",
    "workbench/traffic",
    "Stores every request byte for byte and finds it again with one query language.",
  ],
  [
    "Proxy",
    "workbench/proxy-and-intercept",
    "Captures browsers, phones, containers and terminals, and holds a message while you edit it.",
  ],
  [
    "Inspector",
    "workbench/inspector",
    "Shows a message as text, tree, bytes or page, and explains its sign-in data.",
  ],
  [
    "Replay",
    "workbench/replay",
    "Sends an edited request again and keeps every version, so you can compare or go back.",
  ],
  [
    "Rules",
    "workbench/rules",
    "Rewrites, redirects, mocks, blocks or slows down traffic as it passes.",
  ],
  [
    "Decoder",
    "workbench/decoder",
    "Chains transforms and shows the value after each step.",
  ],
  [
    "Identities",
    "workbench/identities",
    "Keeps test accounts signed in and notices when a session has ended.",
  ],
  [
    "Access matrix",
    "workbench/access-matrix",
    "Repeats requests as every account and puts wrong access at the top.",
  ],
  [
    "Browser",
    "workbench/browser",
    "Links each click to the requests, storage changes and messages it caused.",
  ],
  [
    "Map",
    "workbench/map",
    "Draws hosts, endpoints, roles and objects, and keeps guesses apart from facts.",
  ],
  [
    "Fuzz",
    "workbench/fuzz",
    "Sends controlled variations and groups the answers, so the odd ones stand out.",
  ],
  [
    "Scanner",
    "workbench/scanner",
    "Crawls and checks within a budget, and reports leads instead of verdicts.",
  ],
  [
    "Flows",
    "workbench/flows",
    "Records a login or a checkout as steps that you can edit, debug and repeat.",
  ],
  [
    "Callbacks",
    "workbench/callbacks",
    "Shows when a target contacts your own listener, and which test caused it.",
  ],
  [
    "Findings",
    "workbench/findings",
    "Holds the claim, the proof and the reviews, and exports the report.",
  ],
  [
    "Coverage",
    "workbench/coverage",
    "Shows which parts of the target have no test, and why.",
  ],
  [
    "Agent",
    "workbench/ai-agent",
    "Works through a plan you approved, with a local model or a cloud one.",
  ],
  [
    "MCP",
    "workbench/mcp",
    "Lets Claude Code, Codex and other clients use one project, with their own grants.",
  ],
  [
    "Command line",
    "workbench/command-line",
    "Runs the same commands in terminals, scripts and CI.",
  ],
  [
    "Remote engine",
    "workbench/remote-engine",
    "Keeps long jobs running on your own server, for you or a team.",
  ],
  [
    "Scripts",
    "workbench/scripts",
    "Extends requests, tables, checks and exports in JavaScript or Python.",
  ],
] as const

const PACKS = [
  ["Web", "web", "Injection, access control, login and business logic"],
  ["API", "api", "REST, GraphQL, gRPC and WebSocket"],
  [
    "Infrastructure",
    "infrastructure",
    "Smuggling, caches, races, cloud, DNS and TLS",
  ],
  ["Tools", "tools", "Command lines, CI, supply chain, source code and AI"],
  ["Client", "client", "Browser, desktop and mobile apps"],
  ["Chain", "chain", "Smart contracts, on a local fork only"],
  [
    "WAF Lab",
    "waf-lab",
    "Why a firewall blocked one request, and what is behind it",
  ],
] as const

const STATES = [
  ["Lead", "Something looks wrong. It carries its evidence, and nothing more."],
  ["Reproduced", "The saved steps gave the same result again."],
  ["Challenged", "Somebody tried to disprove it from the evidence alone."],
  [
    "Confirmed",
    "It passed a clean replay, and a person accepted it. Without a second reviewer it is marked as self-reviewed.",
  ],
  [
    "Reported",
    "You exported it, with secrets removed. You submit it yourself.",
  ],
] as const

const PROMISES = [
  ["No paid tier", "No locked features, license keys, usage caps or trial."],
  [
    "No account",
    "The app works offline. Only AI providers you pick have logins.",
  ],
  ["No telemetry", "No analytics. Crash reports stay on your computer."],
  ["No required server", "You host your own callback listener."],
  ["Open formats", "Projects, findings, flows and packs export completely."],
  [
    "Everything public",
    "App, engine, packs, prompts, designs and build scripts.",
  ],
] as const

/** The work of one engagement, in order. */
const STEPS = [
  [
    "Capture",
    "Open the test browser, a phone or a terminal. Each request is stored exactly as it was sent, with the program that sent it.",
  ],
  [
    "Change",
    "Send a request to Replay or Fuzz. Every version stays, so you can always show which request caused which answer.",
  ],
  [
    "Compare",
    "Repeat it as each test account. The access matrix puts the answers next to what you expected.",
  ],
  [
    "Prove",
    "Pin the evidence, reproduce it from a clean session and export a report without secrets.",
  ],
] as const

const SYSTEMS = [
  [
    "Windows",
    "install-windows",
    "Windows 10 22H2 or Windows 11, on x64 or ARM64",
  ],
  ["macOS", "install-macos", "macOS 14 or later, on Apple silicon or Intel"],
  [
    "Linux",
    "install-linux",
    "Ubuntu 22.04, Debian 12 or a current Fedora, on x64 or ARM64",
  ],
] as const

/** The start page. */
export function Landing() {
  return (
    <Frame>
      <main id="main-content" tabIndex={-1} className="landing">
        <section className="opening">
          <h1>
            A workbench for authorized security testing, where every connection
            passes one gate
          </h1>
          <div>
            <p>
              Rawbyte is a free and open-source desktop app. You and an AI agent
              work on the same traffic, with the same tools, inside the same
              scope. Nothing becomes a finding until it is reproduced.
            </p>
            <p className="actions">
              <a className="button" href={DOWNLOAD_URL}>
                Download
              </a>
              <a href={href("/docs/start/first-test/")}>Run a first test</a>
            </p>
          </div>
        </section>

        <section aria-labelledby="gate">
          <Intro id="gate" title="Follow a request through the gate">
            <p>
              Scope is not a setting that tools promise to respect. The gate is
              the only code that may open a connection to a target. Below is its
              own answer for each request, check by check.
            </p>
          </Intro>
          <GateDemo />
          <p className="source-note">
            Output of the gate in this repository for the scope shown. No
            request was sent, and the example supplies the name lookups.{" "}
            <a href={href("/docs/concepts/scope-and-gate/")}>
              How the gate decides
            </a>
          </p>
        </section>

        <section aria-labelledby="project" className="showcase">
          <div>
            <h2 id="project">One project holds the whole test</h2>
            <dl>
              {STEPS.map(([name, text]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>{text}</dd>
                </div>
              ))}
            </dl>
            <p>
              <a href={href("/docs/start/app-tour/")}>A tour of the window</a>
            </p>
          </div>
          <figure>
            <Screenshot theme="dark" />
            <Screenshot theme="light" />
            <figcaption>{SCREENSHOT.caption}</figcaption>
          </figure>
        </section>

        <section aria-labelledby="agent" className="agent">
          <div>
            <h2 id="agent">An agent may ask for anything. You decide</h2>
            <p>
              A button, a script and an agent all run the same command, and the
              same table decides whether it may happen. That holds for the
              built-in agent and for outside clients such as Claude Code. AI is
              optional, and every feature works without it.
            </p>
            <h3>When it asks, you have three answers</h3>
            <dl>
              <dt>Allow once</dt>
              <dd>Exactly this action, now.</dd>
              <dt>Allow all of this kind</dt>
              <dd>
                You read the rule in words first. It has a limit and an end, and
                you can revoke it.
              </dd>
              <dt>Decline with a message</dt>
              <dd>
                Tells the agent what to do instead. No answer also means no.
              </dd>
            </dl>
            <p>
              A wider scope, a higher limit, more permission or deletion for
              good asks every time. You confirm it in a window of the system,
              where no page and no agent can reach the button.
            </p>
          </div>
          <div>
            <Approvals />
            <p className="source-note">
              The rules in the code that applies them.{" "}
              <a href={href("/docs/concepts/permissions-and-approvals/")}>
                Permissions and approvals
              </a>
            </p>
          </div>
        </section>

        <section aria-labelledby="proof" className="proof">
          <Intro id="proof" title="A finding has to survive">
            <p>
              Scanners and models produce plausible claims. Here a claim starts
              as a lead and moves on only with proof. Neither a scanner nor an
              agent can confirm its own result.
            </p>
          </Intro>
          <ol>
            {STATES.map(([name, text]) => (
              <li key={name}>
                <h3>{name}</h3>
                <p>{text}</p>
              </li>
            ))}
          </ol>
        </section>

        <section aria-label="Queries and transforms" className="split">
          <div>
            <h2>One query language everywhere</h2>
            <p>
              Traffic, rules, findings and the command line share it.{" "}
              <a href={href("/docs/reference/query-language/")}>Reference</a>
            </p>
            <Queries />
          </div>
          <div>
            <h2>Transforms that show every step</h2>
            <p>
              {SAMPLES.transforms.count} of them encode, hash, sign, compress
              and decode.{" "}
              <a href={href("/docs/reference/transforms/")}>Reference</a>
            </p>
            <Transforms />
          </div>
        </section>

        <section aria-labelledby="areas">
          <Intro id="areas" title="The workbench">
            <p>
              Each area works by hand, from the command line and through an
              agent, with the same rules. Send a request from one to another
              without copying it.
            </p>
          </Intro>
          <ul className="areas">
            {AREAS.map(([name, file, text]) => (
              <li key={name}>
                <a href={href(`/docs/${file}/`)}>{name}</a>
                <span>{text}</span>
              </li>
            ))}
          </ul>
          <div className="packs">
            <div>
              <h3>
                <a href={href("/docs/packs/overview/")}>Packs</a>
              </h3>
              <p>
                Specialist checks, updated apart from the app. Each check states
                what it sends, what counts as proof and its known false
                positives.
              </p>
            </div>
            <dl>
              {PACKS.map(([name, file, text]) => (
                <div key={name}>
                  <dt>
                    <a href={href(`/docs/packs/${file}/`)}>{name}</a>
                  </dt>
                  <dd>{text}</dd>
                </div>
              ))}
            </dl>
          </div>
        </section>

        <section aria-labelledby="free" className="free">
          <div>
            <h2 id="free">Free and open, with nothing held back</h2>
            <p>
              These are rules for the project. The app, engine and official
              packs use AGPL-3.0-or-later. The pack format and its SDK use
              Apache-2.0, so anyone can write a pack.
            </p>
            <p>
              Each release has checksums, a bill of materials and build
              provenance, so you can check what you install and which source
              code it was built from.
            </p>
          </div>
          <dl>
            {PROMISES.map(([name, text]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>{text}</dd>
              </div>
            ))}
          </dl>
        </section>

        <section aria-labelledby="download" className="download">
          <div>
            <h2 id="download">Download Rawbyte</h2>
            <p>
              Choose the file for your system and processor. Before you open it,{" "}
              <a href={href("/docs/start/verify-a-download/")}>
                verify the download
              </a>{" "}
              with its checksum and build provenance. Windows and macOS warn
              about Rawbyte, because it has no paid certificate. The
              installation pages explain what you will see.
            </p>
            <p className="actions">
              <a className="button" href={DOWNLOAD_URL}>
                Download the latest release
              </a>
              <a href={href("/docs/project/build-from-source/")}>
                Build from source
              </a>
            </p>
          </div>
          <dl>
            {SYSTEMS.map(([name, file, text]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>
                  <span>{text}</span>
                  <a href={href(`/docs/start/${file}/`)}>Install on {name}</a>
                </dd>
              </div>
            ))}
          </dl>
        </section>

        <section aria-labelledby="permission" className="permission">
          <h2 id="permission">Use it only with permission</h2>
          <p>
            Test only systems you own or have clear permission to test. Rawbyte
            enforces the scope you confirm, but it cannot know whether you are
            allowed to test it. You are responsible for following the law and
            the program&apos;s rules.{" "}
            <a href={href("/docs/start/authorized-use/")}>Authorized use</a>
          </p>
        </section>
      </main>
    </Frame>
  )
}

function Intro(props: { id: string; title: string; children: ReactNode }) {
  return (
    <div className="intro">
      <h2 id={props.id}>{props.title}</h2>
      <div>{props.children}</div>
    </div>
  )
}

function Screenshot({ theme }: { theme: "dark" | "light" }) {
  const picture = href(SCREENSHOT.files[theme])
  return (
    // On a phone the text in the picture is readable only at full size.
    <a className={`only-${theme}`} href={picture}>
      <img
        src={picture}
        width={SCREENSHOT.width}
        height={SCREENSHOT.height}
        loading="lazy"
        decoding="async"
        alt={`${SCREENSHOT.alt} Opens at full size.`}
      />
    </a>
  )
}
