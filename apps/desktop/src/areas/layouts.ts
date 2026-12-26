/**
 * What each area contains: its views, toolbar actions and panes.
 *
 * The layouts are data, so every area gets the same resizing, narrow-window and empty-state
 * behavior from one renderer.
 */
import type { ActionId } from "@/actions/actions"
import type { MessageKey } from "@/messages"

import type { AreaId } from "./areas"

type Suffix<Prefix extends string> = MessageKey extends infer Key
  ? Key extends `${Prefix}.${infer Rest}`
    ? Rest
    : never
  : never

/** Names one pane. Its text is in the message file. */
export type PaneId = Suffix<"pane">

/** Names one view of an area. */
export type ViewId = Suffix<"view">

/** Names one table column. */
export type ColumnId = Suffix<"column">

/** One column of a table. */
export type Column = {
  id: ColumnId
  /** Width in 4px steps. A column without one shares the space that is left. */
  width?: number
  /** Numbers that people compare are aligned at the end. */
  isNumber?: boolean
  /** When the table gets narrow, columns with a higher number leave first. 1 always stays. */
  priority: 1 | 2 | 3 | 4
}

/** One pane, which shows its empty state until the engine has something for it. */
export type PaneSpec = {
  kind: "pane"
  id: PaneId
  columns?: readonly Column[]
  /** The next useful action of the empty state. */
  action?: ActionId
}

/** Panes that share a row or column, with a divider between them. */
export type SplitSpec = {
  kind: "split"
  direction: "row" | "column"
  children: readonly { size: number; content: LayoutSpec }[]
}

/** The arrangement of one view. */
export type LayoutSpec = PaneSpec | SplitSpec

/** One view of an area. An area with several shows them as tabs. */
export type ViewSpec = {
  id: ViewId
  /** The most important action comes first and never moves into the More menu. */
  actions: readonly ActionId[]
  hasQueryBar?: boolean
  layout: LayoutSpec
}

/** Areas made of panes. Settings and the agent have their own screens. */
export type PaneArea = Exclude<AreaId, "settings" | "agent">

const pane = (
  id: PaneId,
  options: Omit<PaneSpec, "kind" | "id"> = {}
): PaneSpec => ({ kind: "pane", id, ...options })

const split =
  (direction: SplitSpec["direction"]) =>
  (...children: [size: number, content: LayoutSpec][]): SplitSpec => ({
    kind: "split",
    direction,
    children: children.map(([size, content]) => ({ size, content })),
  })

const row = split("row")
const column = split("column")

const TRAFFIC_COLUMNS: readonly Column[] = [
  { id: "number", width: 14, isNumber: true, priority: 2 },
  { id: "time", width: 24, isNumber: true, priority: 3 },
  { id: "method", width: 18, priority: 1 },
  { id: "host", width: 48, priority: 1 },
  { id: "path", priority: 1 },
  { id: "status", width: 16, isNumber: true, priority: 1 },
  { id: "type", width: 20, priority: 3 },
  { id: "size", width: 20, isNumber: true, priority: 2 },
  { id: "duration", width: 22, isNumber: true, priority: 3 },
  { id: "identity", width: 28, priority: 4 },
  { id: "source", width: 22, priority: 4 },
  { id: "tags", width: 28, priority: 4 },
]

/** Every pane-based area with its views. The first view opens by default. */
export const LAYOUTS: Readonly<
  Record<PaneArea, readonly [ViewSpec, ...ViewSpec[]]>
> = {
  traffic: [
    {
      id: "history",
      hasQueryBar: true,
      actions: [
        "traffic.pause",
        "traffic.saveView",
        "traffic.group",
        "traffic.columns",
        "traffic.compare",
        "traffic.export",
      ],
      layout: column(
        [
          55,
          pane("trafficTable", {
            columns: TRAFFIC_COLUMNS,
            action: "proxy.start",
          }),
        ],
        [45, row([50, pane("request")], [50, pane("response")])]
      ),
    },
    {
      id: "intercept",
      actions: [
        "intercept.toggle",
        "intercept.forward",
        "intercept.drop",
        "intercept.editResponse",
        "intercept.answer",
        "intercept.forwardAll",
      ],
      layout: row(
        [35, pane("interceptQueue", { action: "intercept.toggle" })],
        [65, pane("interceptMessage")]
      ),
    },
  ],
  replay: [
    {
      id: "replay",
      actions: [
        "replay.send",
        "replay.cancel",
        "replay.new",
        "replay.compare",
        "replay.restore",
        "replay.groupSend",
        "replay.duplicate",
        "message.saveEvidence",
      ],
      layout: row(
        [20, column([50, pane("replayTabs")], [50, pane("replayVersions")])],
        [40, pane("replayRequest", { action: "replay.new" })],
        [40, pane("replayResponse")]
      ),
    },
  ],
  map: [
    {
      id: "map",
      actions: ["map.group", "map.fit", "map.compare", "map.export"],
      layout: row(
        [22, pane("mapOutline")],
        [53, pane("mapGraph", { action: "proxy.start" })],
        [25, pane("mapNode")]
      ),
    },
  ],
  identities: [
    {
      id: "identities",
      actions: ["identities.add", "identities.testLogin", "identities.refresh"],
      layout: row(
        [30, pane("identityList", { action: "identities.add" })],
        [40, pane("identityDetails")],
        [30, pane("identityCheck")]
      ),
    },
    {
      id: "matrix",
      actions: [
        "identities.runMatrix",
        "identities.recheck",
        "identities.exportMatrix",
      ],
      layout: row(
        [70, pane("matrix", { action: "identities.runMatrix" })],
        [30, pane("matrixDetails")]
      ),
    },
  ],
  fuzz: [
    {
      id: "fuzzSetup",
      actions: ["fuzz.start", "fuzz.calibrate"],
      layout: row(
        [55, pane("fuzzRequest", { action: "traffic.toFuzz" })],
        [45, column([60, pane("fuzzPositions")], [40, pane("fuzzPreview")])]
      ),
    },
    {
      id: "fuzzResults",
      actions: ["fuzz.stop", "fuzz.pause"],
      layout: column(
        [30, pane("fuzzClusters")],
        [
          70,
          pane("fuzzResults", {
            columns: [
              { id: "number", width: 14, isNumber: true, priority: 2 },
              { id: "values", priority: 1 },
              { id: "status", width: 16, isNumber: true, priority: 1 },
              { id: "size", width: 20, isNumber: true, priority: 1 },
              { id: "duration", width: 22, isNumber: true, priority: 2 },
              { id: "extracts", width: 40, priority: 3 },
              { id: "similarity", width: 26, isNumber: true, priority: 3 },
            ],
          }),
        ]
      ),
    },
  ],
  scanner: [
    {
      id: "scanner",
      actions: [
        "scanner.new",
        "scanner.stop",
        "scanner.pause",
        "scanner.schedule",
      ],
      layout: row(
        [28, pane("scanJobs", { action: "scanner.new" })],
        [
          72,
          column(
            [30, pane("scanProgress")],
            [
              70,
              pane("scanCandidates", {
                columns: [
                  { id: "check", width: 56, priority: 1 },
                  { id: "asset", priority: 1 },
                  { id: "confidence", width: 28, priority: 2 },
                  { id: "evidence", width: 28, priority: 2 },
                  { id: "related", width: 22, isNumber: true, priority: 3 },
                ],
              }),
            ]
          ),
        ]
      ),
    },
  ],
  flows: [
    {
      id: "flows",
      actions: ["flows.run", "flows.record", "flows.addStep", "flows.export"],
      layout: column(
        [
          70,
          row(
            [22, pane("flowSteps")],
            [53, pane("flowCanvas", { action: "flows.record" })],
            [25, pane("flowSettings")]
          ),
        ],
        [30, pane("flowOutput")]
      ),
    },
  ],
  rules: [
    {
      id: "rules",
      actions: ["rules.new", "rules.import", "rules.export"],
      layout: row(
        [30, pane("ruleList", { action: "rules.new" })],
        [35, pane("ruleEditor")],
        [35, pane("rulePreview")]
      ),
    },
  ],
  findings: [
    {
      id: "findings",
      actions: [
        "findings.create",
        "findings.requestReview",
        "findings.confirm",
        "findings.export",
      ],
      layout: row(
        [25, pane("findingList", { action: "findings.create" })],
        [50, pane("findingPage")],
        [25, pane("findingHistory")]
      ),
    },
  ],
  coverage: [
    {
      id: "coverage",
      actions: ["coverage.start", "coverage.exportGaps"],
      layout: row(
        [72, pane("coverageTable", { action: "scope.add" })],
        [28, pane("coverageGaps")]
      ),
    },
  ],
  packs: [
    {
      id: "packsInstalled",
      actions: ["packs.install", "packs.update"],
      layout: row(
        [
          65,
          pane("packList", {
            action: "packs.install",
            columns: [
              { id: "name", priority: 1 },
              { id: "publisher", width: 36, priority: 2 },
              { id: "version", width: 22, priority: 1 },
              { id: "signature", width: 28, priority: 2 },
              { id: "permissions", width: 32, priority: 3 },
              { id: "tests", width: 20, priority: 3 },
            ],
          }),
        ],
        [35, pane("packDetails")]
      ),
    },
    {
      id: "packsAvailable",
      actions: ["packs.install"],
      layout: row(
        [65, pane("packCatalog", { action: "packs.install" })],
        [35, pane("packReview")]
      ),
    },
    {
      id: "packsUpdates",
      actions: ["packs.update"],
      layout: row([65, pane("packUpdates")], [35, pane("packChanges")]),
    },
  ],
  callbacks: [
    {
      id: "callbacks",
      actions: ["callbacks.createMarker", "callbacks.testListener"],
      layout: column(
        [35, row([50, pane("callbackListener")], [50, pane("callbackMarker")])],
        [
          65,
          row(
            [
              68,
              pane("callbackEvents", {
                action: "callbacks.createMarker",
                columns: [
                  { id: "time", width: 24, isNumber: true, priority: 1 },
                  { id: "protocol", width: 22, priority: 1 },
                  { id: "source", width: 36, priority: 2 },
                  { id: "marker", priority: 1 },
                  { id: "test", width: 36, priority: 3 },
                  { id: "label", width: 28, priority: 3 },
                ],
              }),
            ],
            [32, pane("callbackEvent")]
          ),
        ]
      ),
    },
  ],
  browser: [
    {
      id: "browser",
      actions: ["browser.open", "browser.record", "browser.screenshot"],
      layout: row(
        [
          68,
          column(
            [70, pane("browserPage", { action: "browser.open" })],
            [30, pane("browserTimeline")]
          ),
        ],
        [32, pane("browserInspector")]
      ),
    },
  ],
  decoder: [
    {
      id: "decoder",
      actions: [
        "decoder.addStep",
        "decoder.detect",
        "decoder.swap",
        "decoder.compare",
        "decoder.save",
        "decoder.openChain",
      ],
      layout: row(
        [
          55,
          column(
            [32, pane("decoderInput")],
            [68, pane("decoderSteps", { action: "decoder.addStep" })]
          ),
        ],
        [45, pane("decoderOutput")]
      ),
    },
  ],
  project: [
    {
      id: "project",
      actions: [
        "project.new",
        "project.open",
        "project.close",
        "project.import",
        "project.backUp",
      ],
      layout: row(
        [45, pane("projectList", { action: "project.new" })],
        [55, pane("projectSummary")]
      ),
    },
  ],
  scope: [
    {
      id: "scope",
      actions: ["scope.add", "scope.exclude", "scope.import"],
      layout: column(
        [
          78,
          row(
            [
              60,
              column(
                [
                  60,
                  pane("scopeInclude", {
                    action: "scope.add",
                    columns: [
                      { id: "pattern", priority: 1 },
                      { id: "type", width: 24, priority: 1 },
                      { id: "source", width: 28, priority: 2 },
                      { id: "note", width: 40, priority: 3 },
                      { id: "matches", width: 24, isNumber: true, priority: 2 },
                    ],
                  }),
                ],
                [40, pane("scopeExclude")]
              ),
            ],
            [40, pane("scopeLimits")]
          ),
        ],
        [22, pane("scopeTest", { action: "scope.testUrl" })]
      ),
    },
  ],
}
