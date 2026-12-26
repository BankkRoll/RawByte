import * as React from "react"
import {
  CopyIcon,
  MagnifyingGlassIcon,
  SlidersHorizontalIcon,
} from "@phosphor-icons/react"
import type { MessageOutput } from "@rawbyte/protocol"
import { Button } from "@rawbyte/ui/components/button"
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@rawbyte/ui/components/dropdown-menu"
import { Tabs, TabsList, TabsTrigger } from "@rawbyte/ui/components/tabs"
import { type Charset, CHARSETS } from "@rawbyte/ui/lib/message-lines"
import { inert } from "@rawbyte/ui/lib/untrusted-text"

import { useScreenActions } from "@/actions/action-context"
import { CommandMenuItem } from "@/actions/command-menu-item"
import { t } from "@/messages"
import { EmptyState, ErrorState, LoadingState } from "@/states/screen-states"

import { copyBytes, MAX_COPIED_BYTES } from "../clipboard"
import type { CopyForm } from "../copy/write-bytes"
import { bytesOf, joinBytes } from "../format/bytes"
import {
  type CharsetFacts,
  charsetFacts,
  charsetNamed,
} from "../format/charset"
import { codingsOf, readHead, valuesOf } from "../format/head"
import { type Reading, readPage } from "../format/reading"
import { runInSlices } from "../format/slices"
import type { Tree } from "../format/tree"
import { findText } from "../find"
import { formatCount, formatSize } from "../formats"
import {
  memoryDocument,
  type MessageDocument,
  storedDocument,
} from "../message-document"
import type { ExchangeId, FindResult, SideInput } from "../source"
import {
  type FindQuery,
  MESSAGE_VIEWS,
  type MessageView,
  type Traffic,
} from "../traffic-context"
import { useLoaded } from "../use-loaded"
import {
  bodyKind,
  type BodyKind,
  firstView,
  formatBody,
  SYNTAXES,
  toUtf8,
  treeOf,
} from "./body-kind"
import { DocumentView } from "./document-view"
import { FindBar } from "./find-bar"
import { Notice } from "./notice"
import { ReadingView } from "./reading-view"
import { TreeView } from "./tree-view"
import { type Find, useFind } from "./use-find"

const CHECKED_BYTES = 65_536
/** Largest input of Pretty and Tree, in bytes. */
const FORMATTED_BYTES = 4_194_304
/** Largest input of the rendered view, in bytes. */
const RENDERED_BYTES = 524_288
const MOST_MATCHES = 1_000

/** A body after the work that a view needs. */
type Prepared = {
  isCut: boolean
  isDamaged: boolean
} & (
  | {
      view: "pretty"
      document: MessageDocument
      bytes: Uint8Array
      brokenAt: number | null
      isConverted: boolean
    }
  | { view: "tree"; tree: Tree }
  | { view: "rendered"; reading: Reading }
)

type PaneProps = {
  traffic: Traffic
  id: ExchangeId
  side: SideInput
  message: MessageOutput
}

/** Whether a version belongs to the request. */
const isRequest = (side: SideInput) => side === "request" || side === "sent"

/** The request or the response, in the view that suits its content. */
export function MessagePane({
  message,
  ...props
}: Omit<PaneProps, "message"> & { message: MessageOutput | null }) {
  const { side } = props
  const title = t(isRequest(side) ? "inspector.request" : "inspector.response")
  return (
    <section
      aria-label={title}
      data-side={side}
      className="flex size-full min-h-0 min-w-0 flex-col"
    >
      {message === null ? (
        <EmptyState
          title={title}
          description={t(
            isRequest(side) ? "inspector.noRequest" : "inspector.noResponse"
          )}
        />
      ) : (
        <StoredMessage {...props} message={message} />
      )}
    </section>
  )
}

function StoredMessage({ traffic, id, side, message }: PaneProps) {
  const { source, options, setOptions } = traffic
  const { isWrapped, showHidden } = options
  const name = t(isRequest(side) ? "inspector.request" : "inspector.response")
  const panelId = React.useId()
  const [showsDecoded, setShowsDecoded] = React.useState(false)
  const [chosenCharset, setChosenCharset] = React.useState<Charset | null>(null)

  const stored = React.useMemo(
    () => storedDocument(source, id, side, message, false),
    [source, id, side, message]
  )
  const decoded = React.useMemo(
    () => storedDocument(source, id, side, message, true),
    [source, id, side, message]
  )
  const { codings, contentType } = React.useMemo(() => {
    const head = readHead(stored.head)
    return {
      codings: codingsOf(head),
      contentType: valuesOf(head, "content-type")[0] ?? null,
    }
  }, [stored])

  const messageKey = `${id} ${side} ${message.body_size}`
  const facts = useLoaded(messageKey, async (signal) => {
    const { bytes } = await decoded.readBody(0, CHECKED_BYTES, signal)
    return {
      charset: charsetFacts(contentType, bytes),
      kind: bodyKind(contentType, bytes),
    }
  })

  const kind = facts.value?.kind ?? "plain"
  const charset =
    chosenCharset ?? facts.value?.charset.suggested ?? ("utf-8" as const)
  const viewKey = `${side} ${kind}`
  const view = options.views.get(viewKey) ?? firstView(kind)
  const setView = (next: MessageView) =>
    setOptions((old) => ({
      ...old,
      views: new Map(old.views).set(viewKey, next),
    }))

  const isExact = view === "raw" || view === "hex"
  const isDecoded = isExact ? showsDecoded : true
  const isPrepared = !isExact && kind !== "plain"
  const documentKey = `${messageKey} ${isDecoded ? "decoded" : "stored"}`
  const preparedKey = `${documentKey} ${view} ${kind} ${charset}`
  const prepared = useLoaded(
    facts.value && isPrepared && (view !== "rendered" || kind === "html")
      ? preparedKey
      : null,
    (signal) => prepare(decoded, view, kind, charset, signal)
  )

  const isFindOpen = options.findSide === side
  const canFind = view === "pretty" || isExact
  const ready = prepared.value
  const find = useFind(
    isFindOpen && canFind && facts.value && (!isPrepared || ready)
      ? isPrepared
        ? preparedKey
        : documentKey
      : null,
    options.findQuery,
    (query, signal) =>
      isPrepared && ready?.view === "pretty"
        ? findPrepared(ready.bytes, query, signal)
        : source.find(
            {
              id,
              side,
              decoded: isDecoded,
              pattern: query.pattern,
              is_regex: isExact && query.isRegex,
              match_case: query.matchCase,
              limit: MOST_MATCHES,
            },
            signal
          )
  )
  const closeFind = () => setOptions((old) => ({ ...old, findSide: null }))
  const noMatch = find.current === null ? t("find.none") : undefined
  useScreenActions(
    isFindOpen
      ? {
          "message.findNext": { run: () => find.go(1), reason: noMatch },
          "message.findPrevious": { run: () => find.go(-1), reason: noMatch },
        }
      : {}
  )

  const copy = async (what: "message" | "body", form: CopyForm) => {
    const document = isDecoded ? decoded : stored
    const { signal } = new AbortController()
    try {
      const body = await document.readBody(0, MAX_COPIED_BYTES, signal)
      const bytes =
        what === "body" ? body.bytes : joinBytes([document.head, body.bytes])
      await copyBytes(bytes, form, body.hasMore)
    } catch {
      await copyBytes(new Uint8Array(), form, true)
    }
  }

  if (facts.error !== null) {
    return (
      <ErrorState
        title={t("message.failedTitle")}
        reason={facts.error}
        code="traffic.get"
        isDataSafe
        onRetry={facts.retry}
      />
    )
  }

  const { completeness } = message
  return (
    <>
      <div className="flex h-8 shrink-0 items-center gap-1 border-b pr-1 pl-2">
        <h3 className="shrink-0 text-2xs font-medium text-muted-foreground">
          {name}
        </h3>
        <Tabs
          value={view}
          onValueChange={(value) => {
            const next = MESSAGE_VIEWS.find((known) => known === value)
            if (next) setView(next)
          }}
          className="h-full min-w-0 flex-1 [scrollbar-width:none] overflow-x-auto"
        >
          <TabsList
            variant="line"
            aria-label={t("message.views", { side: name.toLowerCase() })}
            className="h-full!"
          >
            {MESSAGE_VIEWS.map((known) => (
              <TabsTrigger key={known} value={known} aria-controls={panelId}>
                {t(`message.${known}`)}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={t("find.label", { side: name.toLowerCase() })}
          aria-pressed={isFindOpen}
          onClick={() =>
            setOptions((old) => ({
              ...old,
              findSide: old.findSide === side ? null : side,
              wantsFindFocus: old.findSide !== side,
            }))
          }
        >
          <MagnifyingGlassIcon />
        </Button>
        <CopyMenu
          name={name}
          side={side}
          onCopy={(what, form) => void copy(what, form)}
        />
        <OptionsMenu
          name={name}
          traffic={traffic}
          facts={facts.value?.charset}
          charset={chosenCharset}
          onCharsetChange={setChosenCharset}
          hasCodings={codings.length > 0 && isExact}
          showsDecoded={showsDecoded}
          onShowsDecodedChange={setShowsDecoded}
        />
      </div>
      {isFindOpen &&
        (canFind ? (
          <FindBar
            traffic={traffic}
            side={name}
            find={find}
            hasRegex={isExact}
            onClose={closeFind}
          />
        ) : (
          <Notice>{t("find.unavailable")}</Notice>
        ))}
      {completeness !== "complete" && (
        <Notice isWarning>
          {t(
            completeness === "size_limit"
              ? "message.sizeLimit"
              : "message.incomplete"
          )}
        </Notice>
      )}
      <PreparedNotices prepared={isPrepared ? ready : undefined} />
      <div
        id={panelId}
        role="tabpanel"
        aria-label={t("message.content", {
          side: name,
          view: t(`message.${view}`),
        })}
        className="min-h-0 flex-1"
      >
        {!facts.value || (isPrepared && prepared.isLoading) ? (
          <LoadingState name={t("message.loading")} />
        ) : prepared.error !== null ? (
          <ErrorState
            title={t("message.failedTitle")}
            reason={prepared.error}
            code="traffic.get"
            isDataSafe
            onRetry={prepared.retry}
          />
        ) : (
          <MessageContent
            name={name}
            documentKey={isPrepared ? preparedKey : documentKey}
            document={isDecoded ? decoded : stored}
            view={view}
            kind={kind}
            charset={charset}
            prepared={ready}
            isWrapped={isWrapped}
            showHidden={showHidden}
            find={find}
            onSelect={(read, place) => {
              // A formatted body has other offsets. The head in front of it is unchanged.
              const isUnchanged =
                place !== null &&
                (!isPrepared ||
                  place.offset + place.length <= decoded.head.length)
              traffic.selectedBytes.set(side, read, {
                id,
                side,
                range: isUnchanged ? { ...place, decoded: isDecoded } : null,
              })
            }}
          />
        )}
      </div>
      <StatusLine
        size={message.body_size}
        contentType={contentType}
        codings={codings}
        isDecoded={isDecoded}
        facts={facts.value?.charset}
        charset={charset}
      />
    </>
  )
}

/** Reads the start of a body and brings it into the form of a view, without blocking the window. */
async function prepare(
  decoded: MessageDocument,
  view: MessageView,
  kind: BodyKind,
  charset: Charset,
  signal: AbortSignal
): Promise<Prepared> {
  const limit = view === "rendered" ? RENDERED_BYTES : FORMATTED_BYTES
  const { bytes, hasMore, isDamaged } = await decoded.readBody(0, limit, signal)
  const body = toUtf8(bytes, charset)
  const common = { isCut: hasMore, isDamaged }
  if (view === "rendered") {
    return {
      ...common,
      view,
      reading: await runInSlices(readPage(body), signal),
    }
  }
  if (kind === "plain") throw new Error("There is no format to apply.")
  if (view === "tree") {
    return {
      ...common,
      view,
      tree: await runInSlices(treeOf(kind, body), signal),
    }
  }
  const formatted =
    body.length === 0
      ? { bytes: body, brokenAt: null }
      : await runInSlices(formatBody(kind, body), signal)
  return {
    ...common,
    view: "pretty",
    document: memoryDocument(decoded.head, formatted.bytes),
    bytes: joinBytes([decoded.head, formatted.bytes]),
    brokenAt: formatted.brokenAt,
    isConverted: charset !== "utf-8",
  }
}

const findPrepared = (
  bytes: Uint8Array,
  { pattern, matchCase }: FindQuery,
  signal: AbortSignal
): Promise<FindResult> =>
  runInSlices(
    findText(bytes, bytesOf(pattern), matchCase, MOST_MATCHES),
    signal
  )

function PreparedNotices({ prepared }: { prepared: Prepared | undefined }) {
  if (!prepared) return null
  const { view, isCut, isDamaged } = prepared
  // A format that is cut by the limit also breaks there, and one message is enough.
  const broken =
    view !== "pretty" || prepared.brokenAt === null || isCut || isDamaged
      ? null
      : prepared.isConverted
        ? t("message.brokenSomewhere")
        : t("message.broken", { offset: formatCount(prepared.brokenAt) })
  return (
    <>
      {isDamaged && <Notice isWarning>{t("message.damaged")}</Notice>}
      {isCut && (
        <Notice>
          {t("message.cut", {
            size: formatSize(
              view === "rendered" ? RENDERED_BYTES : FORMATTED_BYTES
            ),
          })}
        </Notice>
      )}
      {broken !== null && <Notice isWarning>{broken}</Notice>}
      {view === "tree" && prepared.tree.isCut && (
        <Notice>
          {t("message.treeCut", {
            count: formatCount(prepared.tree.nodes.length),
          })}
        </Notice>
      )}
      {view === "tree" && prepared.tree.isBroken && !isCut && (
        <Notice isWarning>{t("message.treeBroken")}</Notice>
      )}
    </>
  )
}

function MessageContent({
  name,
  documentKey,
  document,
  view,
  kind,
  charset,
  prepared,
  isWrapped,
  showHidden,
  find,
  onSelect,
}: {
  name: string
  documentKey: string
  document: MessageDocument
  view: MessageView
  kind: BodyKind
  charset: Charset
  prepared: Prepared | undefined
  isWrapped: boolean
  showHidden: boolean
  find: Find
  onSelect: NonNullable<React.ComponentProps<typeof DocumentView>["onSelect"]>
}) {
  const label = t("message.content", { side: name, view: t(`message.${view}`) })
  if (view === "tree") {
    return prepared?.view === "tree" && prepared.tree.nodes.length > 0 ? (
      <TreeView key={documentKey} tree={prepared.tree} label={label} />
    ) : (
      <EmptyState
        title={t("message.noTreeTitle")}
        description={t("message.noTree")}
      />
    )
  }
  if (view === "rendered") {
    return prepared?.view === "rendered" &&
      prepared.reading.blocks.length > 0 ? (
      <ReadingView key={documentKey} reading={prepared.reading} label={label} />
    ) : (
      <EmptyState
        title={t("message.noRenderedTitle")}
        description={t("message.noRendered")}
      />
    )
  }
  const isFormatted = view === "pretty" && prepared?.view === "pretty"
  return (
    <DocumentView
      // The hex rows and the text rows have nothing in common to keep.
      key={view === "hex" ? "hex" : "text"}
      name={documentKey}
      document={isFormatted ? prepared.document : document}
      label={label}
      charset={isFormatted ? "utf-8" : charset}
      mode={view === "hex" ? "hex" : "text"}
      syntax={view === "pretty" ? SYNTAXES[kind] : "plain"}
      isWrapped={isWrapped}
      showHidden={showHidden}
      find={find}
      onSelect={onSelect}
    />
  )
}

function CopyMenu({
  name,
  side,
  onCopy,
}: {
  name: string
  side: SideInput
  onCopy: (what: "message" | "body", form: CopyForm) => void
}) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={t("message.copy", { side: name.toLowerCase() })}
        >
          <CopyIcon />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-64">
        <DropdownMenuItem onSelect={() => onCopy("message", "text")}>
          {t("message.copyMessage")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => onCopy("body", "text")}>
          {t("message.copyBody")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => onCopy("body", "base64")}>
          {t("message.copyBase64")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => onCopy("body", "hex")}>
          {t("message.copyHex")}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <CommandMenuItem action="message.toDecoder" />
        <DropdownMenuSeparator />
        <CommandMenuItem
          action={
            side === "request" ? "message.askRequest" : "message.askResponse"
          }
        />
        <CommandMenuItem action="message.askSelection" />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

const AUTOMATIC = "automatic"

function OptionsMenu({
  name,
  traffic,
  facts,
  charset,
  onCharsetChange,
  hasCodings,
  showsDecoded,
  onShowsDecodedChange,
}: {
  name: string
  traffic: Traffic
  facts: CharsetFacts | undefined
  /** The chosen character set, or null for the automatic one. */
  charset: Charset | null
  onCharsetChange: (charset: Charset | null) => void
  hasCodings: boolean
  showsDecoded: boolean
  onShowsDecodedChange: (showsDecoded: boolean) => void
}) {
  const { options, setOptions } = traffic
  const { isWrapped, showHidden, isStacked } = options
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={t("message.options", { side: name.toLowerCase() })}
        >
          <SlidersHorizontalIcon />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-60">
        <DropdownMenuCheckboxItem
          checked={isWrapped}
          onCheckedChange={(next) =>
            setOptions((old) => ({ ...old, isWrapped: next }))
          }
        >
          {t("action.message.wrap")}
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={showHidden}
          onCheckedChange={(next) =>
            setOptions((old) => ({ ...old, showHidden: next }))
          }
        >
          {t("action.message.showHidden")}
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={isStacked}
          onCheckedChange={(next) =>
            setOptions((old) => ({ ...old, isStacked: next }))
          }
        >
          {t("action.message.stack")}
        </DropdownMenuCheckboxItem>
        {hasCodings && (
          <DropdownMenuCheckboxItem
            checked={showsDecoded}
            onCheckedChange={onShowsDecodedChange}
          >
            {t("message.showDecoded")}
          </DropdownMenuCheckboxItem>
        )}
        <DropdownMenuSeparator />
        <DropdownMenuSub>
          <DropdownMenuSubTrigger>
            {t("message.charset")}
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="max-h-80 overflow-y-auto">
            <DropdownMenuRadioGroup
              value={charset ?? AUTOMATIC}
              onValueChange={(value) =>
                onCharsetChange(
                  CHARSETS.find((known) => known === value) ?? null
                )
              }
            >
              <DropdownMenuRadioItem value={AUTOMATIC}>
                {t("message.charsetAuto", {
                  name: facts?.suggested ?? "utf-8",
                })}
              </DropdownMenuRadioItem>
              {CHARSETS.map((known) => (
                <DropdownMenuRadioItem key={known} value={known}>
                  {known}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuSubContent>
        </DropdownMenuSub>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function StatusLine({
  size,
  contentType,
  codings,
  isDecoded,
  facts,
  charset,
}: {
  size: number
  contentType: string | null
  codings: readonly string[]
  isDecoded: boolean
  facts: CharsetFacts | undefined
  charset: Charset
}) {
  const declared = facts?.declared ?? null
  const detected = facts?.detected ?? null
  const isUnknown = declared !== null && charsetNamed(declared) === null
  const parts = [
    t("message.size", { size: formatSize(size) }),
    contentType === null ? null : inert(contentType.split(";", 1)[0] ?? "", 80),
    codings.length === 0
      ? null
      : t(isDecoded ? "message.decodedFrom" : "message.encodedAs", {
          codings: inert(codings.join(", "), 80),
        }),
    charset,
    declared === null || declared.toLowerCase() === charset
      ? null
      : t("message.charsetDeclared", { name: inert(declared, 40) }),
    detected === null || detected === charset
      ? null
      : t("message.charsetDetected", { name: detected }),
    isUnknown ? t("message.charsetUnknown") : null,
  ].filter((part) => part !== null)
  const line = parts.join("  ")
  return (
    <p
      title={line}
      data-testid="message-status"
      dir="ltr"
      className="h-6 shrink-0 truncate border-t px-2 text-2xs/6 whitespace-pre text-muted-foreground"
    >
      {line}
    </p>
  )
}
