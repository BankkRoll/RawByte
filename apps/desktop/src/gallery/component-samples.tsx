import * as React from "react"
import {
  FileIcon,
  PaperPlaneTiltIcon,
  TerminalIcon,
  WarningIcon,
} from "@phosphor-icons/react"
import * as UI from "@rawbyte/ui/components/accordion"
import { ActionButton } from "@rawbyte/ui/components/action-button"
import {
  Alert,
  AlertDescription,
  AlertTitle,
} from "@rawbyte/ui/components/alert"
import * as AD from "@rawbyte/ui/components/alert-dialog"
import { AspectRatio } from "@rawbyte/ui/components/aspect-ratio"
import * as At from "@rawbyte/ui/components/attachment"
import * as Av from "@rawbyte/ui/components/avatar"
import { Badge } from "@rawbyte/ui/components/badge"
import * as Bc from "@rawbyte/ui/components/breadcrumb"
import * as Bu from "@rawbyte/ui/components/bubble"
import { Button } from "@rawbyte/ui/components/button"
import {
  ButtonGroup,
  ButtonGroupSeparator,
  ButtonGroupText,
} from "@rawbyte/ui/components/button-group"
import { Calendar } from "@rawbyte/ui/components/calendar"
import * as Ca from "@rawbyte/ui/components/card"
import * as Cr from "@rawbyte/ui/components/carousel"
import * as Ch from "@rawbyte/ui/components/chart"
import { Checkbox } from "@rawbyte/ui/components/checkbox"
import * as Cb from "@rawbyte/ui/components/code-block"
import * as Cl from "@rawbyte/ui/components/collapsible"
import * as Co from "@rawbyte/ui/components/combobox"
import * as Cm from "@rawbyte/ui/components/command"
import * as Cx from "@rawbyte/ui/components/context-menu"
import * as Di from "@rawbyte/ui/components/dialog"
import { DirectionProvider } from "@rawbyte/ui/components/direction"
import * as Dr from "@rawbyte/ui/components/drawer"
import * as Dm from "@rawbyte/ui/components/dropdown-menu"
import * as Em from "@rawbyte/ui/components/empty"
import * as Fi from "@rawbyte/ui/components/field"
import * as Hc from "@rawbyte/ui/components/hover-card"
import { Input } from "@rawbyte/ui/components/input"
import * as Ig from "@rawbyte/ui/components/input-group"
import * as Io from "@rawbyte/ui/components/input-otp"
import * as It from "@rawbyte/ui/components/item"
import { Kbd, KbdGroup } from "@rawbyte/ui/components/kbd"
import { Label } from "@rawbyte/ui/components/label"
import {
  Marker,
  MarkerContent,
  MarkerIcon,
} from "@rawbyte/ui/components/marker"
import * as Mb from "@rawbyte/ui/components/menubar"
import * as Me from "@rawbyte/ui/components/message"
import * as Ms from "@rawbyte/ui/components/message-scroller"
import {
  NativeSelect,
  NativeSelectOption,
} from "@rawbyte/ui/components/native-select"
import * as Nm from "@rawbyte/ui/components/navigation-menu"
import * as Pa from "@rawbyte/ui/components/pagination"
import * as Po from "@rawbyte/ui/components/popover"
import { Progress } from "@rawbyte/ui/components/progress"
import * as Qu from "@rawbyte/ui/components/questionnaire"
import { RadioGroup, RadioGroupItem } from "@rawbyte/ui/components/radio-group"
import * as Re from "@rawbyte/ui/components/resizable"
import { ScrollArea } from "@rawbyte/ui/components/scroll-area"
import * as Se from "@rawbyte/ui/components/select"
import { Separator } from "@rawbyte/ui/components/separator"
import * as Sh from "@rawbyte/ui/components/sheet"
import * as Si from "@rawbyte/ui/components/sidebar"
import { Skeleton } from "@rawbyte/ui/components/skeleton"
import { Slider } from "@rawbyte/ui/components/slider"
import { Toaster } from "@rawbyte/ui/components/sonner"
import { Spinner } from "@rawbyte/ui/components/spinner"
import { Switch } from "@rawbyte/ui/components/switch"
import * as Ta from "@rawbyte/ui/components/table"
import * as Tb from "@rawbyte/ui/components/tabs"
import { methodTone, Tag, type Tone } from "@rawbyte/ui/components/tag"
import { Textarea } from "@rawbyte/ui/components/textarea"
import { useTheme } from "@rawbyte/ui/components/theme-provider"
import { Toggle } from "@rawbyte/ui/components/toggle"
import {
  ToggleGroup,
  ToggleGroupItem,
} from "@rawbyte/ui/components/toggle-group"
import * as Tt from "@rawbyte/ui/components/tooltip"
import * as Tr from "@rawbyte/ui/components/trace"
import { useHighlightedCode } from "@rawbyte/ui/hooks/use-highlighted-code"
import { Line, LineChart } from "recharts"
import { toast } from "sonner"

const REQUEST = `{
  "id": 1042,
  "status": "open", // sample
  "total": 18.5
}`

function Highlighted() {
  const lines = useHighlightedCode(REQUEST, "typescript")
  return lines.map((line, index) => (
    <Cb.CodeBlockLine key={index}>{line}</Cb.CodeBlockLine>
  ))
}

function OpenToasts() {
  React.useEffect(() => {
    toast.success("Saved", { description: "The view was saved.", id: "a" })
    toast.error("Not sent", {
      description: "The connection was refused.",
      id: "b",
      action: { label: "Retry", onClick: () => undefined },
    })
  }, [])
  return <Toaster closeButton expand duration={Infinity} />
}

function ThemeName() {
  const { theme, preference } = useTheme()
  return (
    <p className="text-xs">
      {theme} ({preference})
    </p>
  )
}

const TONES: readonly [Tone, string][] = [
  ["neutral", "None"],
  ["critical", "Critical"],
  ["high", "High"],
  ["medium", "Medium"],
  ["low", "Low"],
  ["informational", "Info"],
  ["success", "Done"],
  ["warning", "Waiting"],
  ["info", "Running"],
  ["error", "Failed"],
  ["scope-in", "In scope"],
  ["scope-out", "Out of scope"],
  ["scope-expiring", "Expires in 3 h"],
  ["scope-expired", "Expired"],
]

const FRUITS = ["GET", "POST", "PUT", "DELETE"]

/** One sample for each component file, by file name. Overlays start open. */
export const COMPONENT_SAMPLES: Readonly<
  Record<string, () => React.ReactNode>
> = {
  accordion: () => (
    <UI.Accordion type="single" collapsible defaultValue="a" className="w-full">
      {["a", "b"].map((id) => (
        <UI.AccordionItem key={id} value={id}>
          <UI.AccordionTrigger>Section {id}</UI.AccordionTrigger>
          <UI.AccordionContent>Content of section {id}.</UI.AccordionContent>
        </UI.AccordionItem>
      ))}
    </UI.Accordion>
  ),
  "action-button": () => (
    <div className="flex gap-2">
      <ActionButton label="Send" shortcut="Ctrl+Enter">
        Send
      </ActionButton>
      <ActionButton label="Send" unavailable="The engine is not connected.">
        Send
      </ActionButton>
      <ActionButton
        label="Export"
        variant="outline"
        unavailable="Nothing is selected."
      >
        Export
      </ActionButton>
    </div>
  ),
  alert: () => (
    <>
      <Alert>
        <WarningIcon />
        <AlertTitle>Scope expires soon</AlertTitle>
        <AlertDescription>Traffic stops in 3 hours.</AlertDescription>
      </Alert>
      <Alert variant="destructive">
        <WarningIcon />
        <AlertTitle>Capture stopped</AlertTitle>
        <AlertDescription>The disk is full.</AlertDescription>
      </Alert>
    </>
  ),
  "alert-dialog": () => (
    <AD.AlertDialog defaultOpen>
      <AD.AlertDialogTrigger asChild>
        <Button variant="outline">Open</Button>
      </AD.AlertDialogTrigger>
      <AD.AlertDialogContent>
        <AD.AlertDialogHeader>
          <AD.AlertDialogTitle>Delete this request?</AD.AlertDialogTitle>
          <AD.AlertDialogDescription>
            The request and its response are removed for good.
          </AD.AlertDialogDescription>
        </AD.AlertDialogHeader>
        <AD.AlertDialogFooter>
          <AD.AlertDialogCancel>Cancel</AD.AlertDialogCancel>
          <AD.AlertDialogAction variant="destructive">
            Delete
          </AD.AlertDialogAction>
        </AD.AlertDialogFooter>
      </AD.AlertDialogContent>
    </AD.AlertDialog>
  ),
  "aspect-ratio": () => (
    <div className="w-64">
      <AspectRatio ratio={16 / 9} className="border bg-muted" />
    </div>
  ),
  attachment: () => (
    <At.AttachmentGroup>
      {(["done", "uploading", "error"] as const).map((state) => (
        <At.Attachment key={state} state={state}>
          <At.AttachmentMedia>
            <FileIcon />
          </At.AttachmentMedia>
          <At.AttachmentContent>
            <At.AttachmentTitle>response.json</At.AttachmentTitle>
            <At.AttachmentDescription>{state}</At.AttachmentDescription>
          </At.AttachmentContent>
        </At.Attachment>
      ))}
    </At.AttachmentGroup>
  ),
  avatar: () => (
    <Av.AvatarGroup>
      <Av.Avatar>
        <Av.AvatarFallback>AB</Av.AvatarFallback>
        <Av.AvatarBadge />
      </Av.Avatar>
      <Av.Avatar size="lg">
        <Av.AvatarFallback>CD</Av.AvatarFallback>
      </Av.Avatar>
      <Av.AvatarGroupCount>+3</Av.AvatarGroupCount>
    </Av.AvatarGroup>
  ),
  badge: () => (
    <div className="flex flex-wrap gap-2">
      {(
        [
          "default",
          "secondary",
          "destructive",
          "outline",
          "ghost",
          "link",
        ] as const
      ).map((variant) => (
        <Badge key={variant} variant={variant}>
          {variant}
        </Badge>
      ))}
    </div>
  ),
  breadcrumb: () => (
    <Bc.Breadcrumb>
      <Bc.BreadcrumbList>
        <Bc.BreadcrumbItem>
          <Bc.BreadcrumbLink href="#gallery">Project</Bc.BreadcrumbLink>
        </Bc.BreadcrumbItem>
        <Bc.BreadcrumbSeparator />
        <Bc.BreadcrumbItem>
          <Bc.BreadcrumbEllipsis />
        </Bc.BreadcrumbItem>
        <Bc.BreadcrumbSeparator />
        <Bc.BreadcrumbItem>
          <Bc.BreadcrumbPage>Request</Bc.BreadcrumbPage>
        </Bc.BreadcrumbItem>
      </Bc.BreadcrumbList>
    </Bc.Breadcrumb>
  ),
  bubble: () => (
    <Bu.BubbleGroup className="w-full gap-8">
      {(
        [
          "default",
          "secondary",
          "muted",
          "tinted",
          "outline",
          "ghost",
          "destructive",
        ] as const
      ).map((variant, index) => (
        <Bu.Bubble
          key={variant}
          variant={variant}
          align={index % 2 === 0 ? "start" : "end"}
        >
          <Bu.BubbleContent>{variant} message</Bu.BubbleContent>
          <Bu.BubbleReactions>
            <span>OK</span>
          </Bu.BubbleReactions>
        </Bu.Bubble>
      ))}
    </Bu.BubbleGroup>
  ),
  button: () => (
    <>
      <div className="flex flex-wrap gap-2">
        {(
          [
            "default",
            "outline",
            "secondary",
            "ghost",
            "destructive",
            "stop",
            "link",
          ] as const
        ).map((variant) => (
          <Button key={variant} variant={variant}>
            {variant}
          </Button>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {(["xs", "sm", "default", "lg"] as const).map((size) => (
          <Button key={size} size={size} variant="outline">
            <PaperPlaneTiltIcon /> {size}
          </Button>
        ))}
        <Button size="icon" aria-label="Send">
          <PaperPlaneTiltIcon />
        </Button>
        <Button disabled>Disabled</Button>
        <Button aria-invalid variant="outline">
          Invalid
        </Button>
      </div>
    </>
  ),
  "button-group": () => (
    <ButtonGroup>
      <ButtonGroupText>GET</ButtonGroupText>
      <Button variant="outline">Send</Button>
      <ButtonGroupSeparator />
      <Button variant="outline">Copy</Button>
    </ButtonGroup>
  ),
  calendar: () => (
    <Calendar
      mode="range"
      defaultMonth={new Date(2026, 0)}
      selected={{ from: new Date(2026, 0, 12), to: new Date(2026, 0, 16) }}
      className="border"
    />
  ),
  card: () => (
    <Ca.Card className="w-80">
      <Ca.CardHeader>
        <Ca.CardTitle>Session</Ca.CardTitle>
        <Ca.CardDescription>Expires in 20 minutes</Ca.CardDescription>
      </Ca.CardHeader>
      <Ca.CardContent>One identity uses it.</Ca.CardContent>
      <Ca.CardFooter>
        <Button variant="outline">Refresh</Button>
      </Ca.CardFooter>
    </Ca.Card>
  ),
  carousel: () => (
    <Cr.Carousel className="mx-12 w-64">
      <Cr.CarouselContent>
        {[1, 2, 3].map((slide) => (
          <Cr.CarouselItem key={slide}>
            <div className="flex h-24 items-center justify-center border">
              {slide}
            </div>
          </Cr.CarouselItem>
        ))}
      </Cr.CarouselContent>
      <Cr.CarouselPrevious />
      <Cr.CarouselNext />
    </Cr.Carousel>
  ),
  chart: () => (
    <Ch.ChartContainer
      className="h-48 w-full"
      config={{
        read: { label: "Read", color: "var(--chart-2)" },
        write: {
          label: "Write",
          theme: { dark: "var(--chart-1)", light: "var(--chart-5)" },
        },
      }}
    >
      <LineChart
        data={[
          { read: 4, write: 2 },
          { read: 9, write: 3 },
          { read: 6, write: 7 },
        ]}
      >
        <Ch.ChartTooltip
          defaultIndex={1}
          active
          content={<Ch.ChartTooltipContent hideLabel />}
        />
        <Ch.ChartLegend content={<Ch.ChartLegendContent />} />
        <Line dataKey="read" stroke="var(--color-read)" />
        <Line dataKey="write" stroke="var(--color-write)" />
      </LineChart>
    </Ch.ChartContainer>
  ),
  checkbox: () => (
    <div className="flex gap-4">
      <Checkbox aria-label="Off" />
      <Checkbox aria-label="On" defaultChecked />
      <Checkbox aria-label="Disabled" disabled />
      <Checkbox aria-label="Invalid" aria-invalid />
    </div>
  ),
  "code-block": () => (
    <Cb.CodeBlock>
      <Cb.CodeBlockHeader>
        <Cb.CodeBlockTitle>
          <TerminalIcon />
          response.json
        </Cb.CodeBlockTitle>
        <Cb.CodeBlockActions>
          <Cb.CodeBlockCopyButton value={REQUEST} />
        </Cb.CodeBlockActions>
      </Cb.CodeBlockHeader>
      <Cb.CodeBlockContent lineNumbers>
        <Highlighted />
      </Cb.CodeBlockContent>
    </Cb.CodeBlock>
  ),
  collapsible: () => (
    <Cl.Collapsible defaultOpen>
      <Cl.CollapsibleTrigger asChild>
        <Button variant="outline">Headers</Button>
      </Cl.CollapsibleTrigger>
      <Cl.CollapsibleContent>content-type: text/html</Cl.CollapsibleContent>
    </Cl.Collapsible>
  ),
  combobox: () => (
    <Co.Combobox items={FRUITS} defaultOpen defaultValue="POST">
      <Co.ComboboxInput aria-label="Method" placeholder="Method" showClear />
      <Co.ComboboxContent>
        <Co.ComboboxEmpty>No method</Co.ComboboxEmpty>
        <Co.ComboboxList>
          {(item: string) => (
            <Co.ComboboxItem key={item} value={item}>
              {item}
            </Co.ComboboxItem>
          )}
        </Co.ComboboxList>
      </Co.ComboboxContent>
    </Co.Combobox>
  ),
  command: () => (
    <Cm.Command label="Commands" className="border">
      <Cm.CommandInput placeholder="Find" />
      <Cm.CommandList>
        <Cm.CommandEmpty>None</Cm.CommandEmpty>
        <Cm.CommandGroup heading="Go to">
          <Cm.CommandItem>
            Traffic <Cm.CommandShortcut>Ctrl+1</Cm.CommandShortcut>
          </Cm.CommandItem>
          <Cm.CommandItem disabled>Replay</Cm.CommandItem>
        </Cm.CommandGroup>
      </Cm.CommandList>
    </Cm.Command>
  ),
  "context-menu": () => (
    <Cx.ContextMenu>
      <Cx.ContextMenuTrigger asChild>
        <div className="border p-8 text-xs" data-open="context">
          Right-click here
        </div>
      </Cx.ContextMenuTrigger>
      <Cx.ContextMenuContent>
        <Cx.ContextMenuLabel>Request</Cx.ContextMenuLabel>
        <Cx.ContextMenuItem>
          Send to Replay <Cx.ContextMenuShortcut>Ctrl+R</Cx.ContextMenuShortcut>
        </Cx.ContextMenuItem>
        <Cx.ContextMenuCheckboxItem checked>Pinned</Cx.ContextMenuCheckboxItem>
        <Cx.ContextMenuSeparator />
        <Cx.ContextMenuItem variant="destructive">Delete</Cx.ContextMenuItem>
      </Cx.ContextMenuContent>
    </Cx.ContextMenu>
  ),
  dialog: () => (
    <Di.Dialog defaultOpen>
      <Di.DialogTrigger asChild>
        <Button variant="outline">Open</Button>
      </Di.DialogTrigger>
      <Di.DialogContent>
        <Di.DialogHeader>
          <Di.DialogTitle>Save view</Di.DialogTitle>
          <Di.DialogDescription>Give the filters a name.</Di.DialogDescription>
        </Di.DialogHeader>
        <Input aria-label="Name" defaultValue="Errors" />
        <Di.DialogFooter>
          <Button>Save</Button>
        </Di.DialogFooter>
      </Di.DialogContent>
    </Di.Dialog>
  ),
  direction: () => (
    <DirectionProvider dir="rtl">
      <div dir="rtl" className="border p-2 text-xs">
        Right to left
      </div>
    </DirectionProvider>
  ),
  drawer: () => (
    <Dr.Drawer defaultOpen>
      <Dr.DrawerTrigger asChild>
        <Button variant="outline">Open</Button>
      </Dr.DrawerTrigger>
      <Dr.DrawerContent>
        <Dr.DrawerHeader>
          <Dr.DrawerTitle>Filters</Dr.DrawerTitle>
          <Dr.DrawerDescription>Choose what is shown.</Dr.DrawerDescription>
        </Dr.DrawerHeader>
        <Dr.DrawerFooter>
          <Button>Apply</Button>
        </Dr.DrawerFooter>
      </Dr.DrawerContent>
    </Dr.Drawer>
  ),
  "dropdown-menu": () => (
    <Dm.DropdownMenu defaultOpen>
      <Dm.DropdownMenuTrigger asChild>
        <Button variant="outline">Menu</Button>
      </Dm.DropdownMenuTrigger>
      <Dm.DropdownMenuContent className="w-56">
        <Dm.DropdownMenuLabel>Request</Dm.DropdownMenuLabel>
        <Dm.DropdownMenuItem>
          Copy <Dm.DropdownMenuShortcut>Ctrl+C</Dm.DropdownMenuShortcut>
        </Dm.DropdownMenuItem>
        <Dm.DropdownMenuCheckboxItem checked>
          Wrap lines
        </Dm.DropdownMenuCheckboxItem>
        <Dm.DropdownMenuSeparator />
        <Dm.DropdownMenuRadioGroup value="raw">
          <Dm.DropdownMenuRadioItem value="raw">Raw</Dm.DropdownMenuRadioItem>
          <Dm.DropdownMenuRadioItem value="hex">Hex</Dm.DropdownMenuRadioItem>
        </Dm.DropdownMenuRadioGroup>
        <Dm.DropdownMenuSub defaultOpen>
          <Dm.DropdownMenuSubTrigger>Export</Dm.DropdownMenuSubTrigger>
          <Dm.DropdownMenuSubContent>
            <Dm.DropdownMenuItem>HAR</Dm.DropdownMenuItem>
          </Dm.DropdownMenuSubContent>
        </Dm.DropdownMenuSub>
        <Dm.DropdownMenuItem variant="destructive">Delete</Dm.DropdownMenuItem>
      </Dm.DropdownMenuContent>
    </Dm.DropdownMenu>
  ),
  empty: () => (
    <Em.Empty className="border">
      <Em.EmptyHeader>
        <Em.EmptyMedia variant="icon">
          <FileIcon />
        </Em.EmptyMedia>
        <Em.EmptyTitle>No files</Em.EmptyTitle>
        <Em.EmptyDescription>Exported files appear here.</Em.EmptyDescription>
      </Em.EmptyHeader>
      <Em.EmptyContent>
        <Button variant="outline">Export</Button>
      </Em.EmptyContent>
    </Em.Empty>
  ),
  field: () => (
    <Fi.FieldSet className="w-80">
      <Fi.FieldLegend>Listener</Fi.FieldLegend>
      <Fi.FieldGroup>
        <Fi.Field>
          <Fi.FieldLabel htmlFor="address">Address</Fi.FieldLabel>
          <Input id="address" defaultValue="127.0.0.1" />
          <Fi.FieldDescription>
            Only this computer can use it.
          </Fi.FieldDescription>
        </Fi.Field>
        <Fi.FieldSeparator>or</Fi.FieldSeparator>
        <Fi.Field data-invalid>
          <Fi.FieldLabel htmlFor="port">Port</Fi.FieldLabel>
          <Input id="port" aria-invalid defaultValue="99999" />
          <Fi.FieldError>Use a port from 1 to 65535.</Fi.FieldError>
        </Fi.Field>
      </Fi.FieldGroup>
    </Fi.FieldSet>
  ),
  "hover-card": () => (
    <Hc.HoverCard defaultOpen>
      <Hc.HoverCardTrigger asChild>
        <Button variant="link">api.sample.test</Button>
      </Hc.HoverCardTrigger>
      <Hc.HoverCardContent>One address, two services.</Hc.HoverCardContent>
    </Hc.HoverCard>
  ),
  input: () => (
    <div className="flex w-80 flex-col gap-2">
      <Input aria-label="Host" placeholder="Host" />
      <Input aria-label="Disabled" disabled defaultValue="Disabled" />
      <Input aria-label="Invalid" aria-invalid defaultValue="Invalid" />
      <Input aria-label="File" type="file" />
    </div>
  ),
  "input-group": () => (
    <div className="flex w-80 flex-col gap-2">
      <Ig.InputGroup>
        <Ig.InputGroupAddon>
          <Ig.InputGroupText>https://</Ig.InputGroupText>
        </Ig.InputGroupAddon>
        <Ig.InputGroupInput aria-label="URL" defaultValue="sample.test" />
        <Ig.InputGroupAddon align="inline-end">
          <Kbd>Enter</Kbd>
        </Ig.InputGroupAddon>
      </Ig.InputGroup>
      <Ig.InputGroup>
        <Ig.InputGroupTextarea aria-label="Task" placeholder="Task" />
        <Ig.InputGroupAddon align="block-end">
          <Ig.InputGroupButton className="ml-auto">Ask</Ig.InputGroupButton>
        </Ig.InputGroupAddon>
      </Ig.InputGroup>
    </div>
  ),
  "input-otp": () => (
    <Io.InputOTP maxLength={4} aria-label="Code" defaultValue="12">
      <Io.InputOTPGroup>
        <Io.InputOTPSlot index={0} />
        <Io.InputOTPSlot index={1} />
      </Io.InputOTPGroup>
      <Io.InputOTPSeparator />
      <Io.InputOTPGroup>
        <Io.InputOTPSlot index={2} />
        <Io.InputOTPSlot index={3} />
      </Io.InputOTPGroup>
    </Io.InputOTP>
  ),
  item: () => (
    <It.ItemGroup className="w-80">
      <It.Item role="listitem" variant="outline">
        <It.ItemMedia variant="icon">
          <FileIcon />
        </It.ItemMedia>
        <It.ItemContent>
          <It.ItemTitle>Web checks</It.ItemTitle>
          <It.ItemDescription>42 checks</It.ItemDescription>
        </It.ItemContent>
        <It.ItemActions>
          <Button variant="outline">Open</Button>
        </It.ItemActions>
      </It.Item>
    </It.ItemGroup>
  ),
  kbd: () => (
    <KbdGroup>
      <Kbd>Ctrl</Kbd>
      <Kbd>K</Kbd>
    </KbdGroup>
  ),
  label: () => (
    <Label>
      <Checkbox /> Follow redirects
    </Label>
  ),
  marker: () => (
    <Marker>
      <MarkerIcon>
        <WarningIcon />
      </MarkerIcon>
      <MarkerContent>Session renewed</MarkerContent>
    </Marker>
  ),
  menubar: () => (
    <Mb.Menubar defaultValue="file">
      <Mb.MenubarMenu value="file">
        <Mb.MenubarTrigger>File</Mb.MenubarTrigger>
        <Mb.MenubarContent>
          <Mb.MenubarItem>
            Open <Mb.MenubarShortcut>Ctrl+O</Mb.MenubarShortcut>
          </Mb.MenubarItem>
          <Mb.MenubarSeparator />
          <Mb.MenubarItem>Close</Mb.MenubarItem>
        </Mb.MenubarContent>
      </Mb.MenubarMenu>
      <Mb.MenubarMenu value="edit">
        <Mb.MenubarTrigger>Edit</Mb.MenubarTrigger>
      </Mb.MenubarMenu>
    </Mb.Menubar>
  ),
  message: () => (
    <Me.MessageGroup className="w-full">
      <Me.Message>
        <Me.MessageAvatar>
          <Av.Avatar>
            <Av.AvatarFallback>AG</Av.AvatarFallback>
          </Av.Avatar>
        </Me.MessageAvatar>
        <Me.MessageContent>
          <Me.MessageHeader>Agent</Me.MessageHeader>
          <Bu.Bubble variant="muted">
            <Bu.BubbleContent>Two orders can be read.</Bu.BubbleContent>
          </Bu.Bubble>
          <Me.MessageFooter>12:04</Me.MessageFooter>
        </Me.MessageContent>
      </Me.Message>
    </Me.MessageGroup>
  ),
  "message-scroller": () => (
    <Ms.MessageScrollerProvider>
      <div className="h-48 w-full border">
        <Ms.MessageScroller>
          <Ms.MessageScrollerViewport>
            <Ms.MessageScrollerContent>
              {Array.from({ length: 12 }, (_, index) => (
                <Ms.MessageScrollerItem key={index} className="px-3 text-xs">
                  Message {index + 1}
                </Ms.MessageScrollerItem>
              ))}
            </Ms.MessageScrollerContent>
          </Ms.MessageScrollerViewport>
          <Ms.MessageScrollerButton />
        </Ms.MessageScroller>
      </div>
    </Ms.MessageScrollerProvider>
  ),
  "native-select": () => (
    <NativeSelect aria-label="Method">
      {FRUITS.map((method) => (
        <NativeSelectOption key={method}>{method}</NativeSelectOption>
      ))}
    </NativeSelect>
  ),
  "navigation-menu": () => (
    <Nm.NavigationMenu defaultValue="docs">
      <Nm.NavigationMenuList>
        <Nm.NavigationMenuItem value="docs">
          <Nm.NavigationMenuTrigger>Reference</Nm.NavigationMenuTrigger>
          <Nm.NavigationMenuContent>
            <Nm.NavigationMenuLink href="#gallery">
              Query language
            </Nm.NavigationMenuLink>
          </Nm.NavigationMenuContent>
        </Nm.NavigationMenuItem>
      </Nm.NavigationMenuList>
    </Nm.NavigationMenu>
  ),
  pagination: () => (
    <Pa.Pagination>
      <Pa.PaginationContent>
        <Pa.PaginationItem>
          <Pa.PaginationPrevious href="#gallery/pagination" />
        </Pa.PaginationItem>
        <Pa.PaginationItem>
          <Pa.PaginationLink href="#gallery/pagination" isActive>
            1
          </Pa.PaginationLink>
        </Pa.PaginationItem>
        <Pa.PaginationItem>
          <Pa.PaginationEllipsis />
        </Pa.PaginationItem>
        <Pa.PaginationItem>
          <Pa.PaginationNext href="#gallery/pagination" />
        </Pa.PaginationItem>
      </Pa.PaginationContent>
    </Pa.Pagination>
  ),
  popover: () => (
    <Po.Popover defaultOpen>
      <Po.PopoverTrigger asChild>
        <Button variant="outline">Columns</Button>
      </Po.PopoverTrigger>
      <Po.PopoverContent>
        <Po.PopoverHeader>
          <Po.PopoverTitle>Columns</Po.PopoverTitle>
          <Po.PopoverDescription>Choose what to show.</Po.PopoverDescription>
        </Po.PopoverHeader>
      </Po.PopoverContent>
    </Po.Popover>
  ),
  progress: () => <Progress value={60} aria-label="Import" />,
  questionnaire: () => (
    <Qu.Questionnaire>
      <Qu.QuestionnaireProgress />
      <Qu.QuestionnaireItem name="access">
        <Qu.QuestionnaireTitle>What may the agent do?</Qu.QuestionnaireTitle>
        <Qu.QuestionnaireDescription>
          You can change this later.
        </Qu.QuestionnaireDescription>
        <Qu.QuestionnaireChoices>
          <Qu.QuestionnaireChoice value="look">
            Read
            <Qu.QuestionnaireChoiceDescription>
              Nothing is sent.
            </Qu.QuestionnaireChoiceDescription>
          </Qu.QuestionnaireChoice>
          <Qu.QuestionnaireChoice value="ask">Ask first</Qu.QuestionnaireChoice>
        </Qu.QuestionnaireChoices>
      </Qu.QuestionnaireItem>
      <Qu.QuestionnaireActions>
        <Qu.QuestionnaireNext />
        <Qu.QuestionnaireSubmit />
      </Qu.QuestionnaireActions>
    </Qu.Questionnaire>
  ),
  "radio-group": () => (
    <RadioGroup defaultValue="once" aria-label="Approval">
      {["once", "run", "disabled"].map((value) => (
        <Label key={value}>
          <RadioGroupItem value={value} disabled={value === "disabled"} />
          {value}
        </Label>
      ))}
    </RadioGroup>
  ),
  resizable: () => (
    <div className="h-48 w-full border text-xs">
      <Re.ResizablePanelGroup>
        <Re.ResizablePanel>
          <div className="p-2">Request</div>
        </Re.ResizablePanel>
        <Re.ResizableHandle withHandle aria-label="Resize" />
        <Re.ResizablePanel>
          <div className="p-2">Response</div>
        </Re.ResizablePanel>
      </Re.ResizablePanelGroup>
    </div>
  ),
  "scroll-area": () => (
    <ScrollArea type="always" className="h-32 w-64 border">
      <div className="p-2 text-xs/5 whitespace-pre">
        {Array.from({ length: 20 }, (_, index) => `Line ${index + 1}`).join(
          "\n"
        )}
      </div>
    </ScrollArea>
  ),
  select: () => (
    <Se.Select defaultOpen defaultValue="GET">
      <Se.SelectTrigger aria-label="Method">
        <Se.SelectValue />
      </Se.SelectTrigger>
      <Se.SelectContent>
        <Se.SelectGroup>
          <Se.SelectLabel>Method</Se.SelectLabel>
          {FRUITS.map((method) => (
            <Se.SelectItem key={method} value={method}>
              {method}
            </Se.SelectItem>
          ))}
        </Se.SelectGroup>
      </Se.SelectContent>
    </Se.Select>
  ),
  separator: () => <Separator />,
  sheet: () => (
    <Sh.Sheet defaultOpen>
      <Sh.SheetTrigger asChild>
        <Button variant="outline">Open</Button>
      </Sh.SheetTrigger>
      <Sh.SheetContent>
        <Sh.SheetHeader>
          <Sh.SheetTitle>Details</Sh.SheetTitle>
          <Sh.SheetDescription>About the selected row.</Sh.SheetDescription>
        </Sh.SheetHeader>
      </Sh.SheetContent>
    </Sh.Sheet>
  ),
  sidebar: () => (
    <div className="h-64 w-full border">
      <Si.SidebarProvider className="h-full min-h-0">
        <Si.Sidebar collapsible="none">
          <Si.SidebarHeader>
            <Si.SidebarInput aria-label="Find" placeholder="Find" />
          </Si.SidebarHeader>
          <Si.SidebarContent>
            <Si.SidebarGroup>
              <Si.SidebarGroupLabel>Areas</Si.SidebarGroupLabel>
              <Si.SidebarMenu>
                <Si.SidebarMenuItem>
                  <Si.SidebarMenuButton isActive>Traffic</Si.SidebarMenuButton>
                  <Si.SidebarMenuBadge>3</Si.SidebarMenuBadge>
                </Si.SidebarMenuItem>
                <Si.SidebarMenuItem>
                  <Si.SidebarMenuButton variant="outline">
                    Replay
                  </Si.SidebarMenuButton>
                </Si.SidebarMenuItem>
              </Si.SidebarMenu>
            </Si.SidebarGroup>
          </Si.SidebarContent>
        </Si.Sidebar>
      </Si.SidebarProvider>
    </div>
  ),
  skeleton: () => <Skeleton className="h-4 w-64" />,
  slider: () => (
    <Slider defaultValue={[20, 60]} aria-label="Rate" className="w-64" />
  ),
  sonner: () => <OpenToasts />,
  spinner: () => <Spinner />,
  switch: () => (
    <div className="flex items-center gap-4">
      <Switch aria-label="Off" />
      <Switch aria-label="On" defaultChecked />
      <Switch aria-label="Small" size="sm" defaultChecked />
      <Switch aria-label="Disabled" disabled />
    </div>
  ),
  table: () => (
    <Ta.Table>
      <Ta.TableCaption>Sample requests</Ta.TableCaption>
      <Ta.TableHeader>
        <Ta.TableRow>
          <Ta.TableHead>Method</Ta.TableHead>
          <Ta.TableHead>Path</Ta.TableHead>
          <Ta.TableHead className="text-right">Size</Ta.TableHead>
        </Ta.TableRow>
      </Ta.TableHeader>
      <Ta.TableBody>
        <Ta.TableRow data-state="selected">
          <Ta.TableCell>GET</Ta.TableCell>
          <Ta.TableCell>/v1/orders</Ta.TableCell>
          <Ta.TableCell className="text-right">1,204</Ta.TableCell>
        </Ta.TableRow>
      </Ta.TableBody>
    </Ta.Table>
  ),
  tabs: () => (
    <>
      {(["default", "line"] as const).map((variant) => (
        <Tb.Tabs key={variant} defaultValue="raw">
          <Tb.TabsList variant={variant} aria-label={variant}>
            <Tb.TabsTrigger value="raw">Raw</Tb.TabsTrigger>
            <Tb.TabsTrigger value="hex">Hex</Tb.TabsTrigger>
            <Tb.TabsTrigger value="tree" disabled>
              Tree
            </Tb.TabsTrigger>
          </Tb.TabsList>
          <Tb.TabsContent value="raw">Raw view</Tb.TabsContent>
          <Tb.TabsContent value="hex">Hex view</Tb.TabsContent>
        </Tb.Tabs>
      ))}
    </>
  ),
  tag: () => (
    <div className="flex flex-wrap gap-2">
      {TONES.map(([tone, text]) => (
        <Tag key={tone} tone={tone}>
          {text}
        </Tag>
      ))}
      {["GET", "POST", "DELETE", "PROPFIND"].map((method) => (
        <Tag key={method} tone={methodTone(method)}>
          {method}
        </Tag>
      ))}
    </div>
  ),
  textarea: () => (
    <Textarea aria-label="Note" placeholder="Note" className="w-80" />
  ),
  "theme-provider": () => <ThemeName />,
  toggle: () => (
    <div className="flex gap-2">
      <Toggle aria-label="Wrap" defaultPressed>
        Wrap
      </Toggle>
      <Toggle aria-label="Hex" variant="outline">
        Hex
      </Toggle>
    </div>
  ),
  "toggle-group": () => (
    <ToggleGroup
      type="single"
      variant="outline"
      spacing={0}
      defaultValue="dark"
      aria-label="Theme"
    >
      <ToggleGroupItem value="dark">Dark</ToggleGroupItem>
      <ToggleGroupItem value="light">Light</ToggleGroupItem>
    </ToggleGroup>
  ),
  tooltip: () => (
    <Tt.Tooltip defaultOpen>
      <Tt.TooltipTrigger asChild>
        <Button variant="outline">Send</Button>
      </Tt.TooltipTrigger>
      <Tt.TooltipContent>
        Send <Kbd>Ctrl+Enter</Kbd>
      </Tt.TooltipContent>
    </Tt.Tooltip>
  ),
  trace: () => (
    <Tr.Trace>
      <Tr.TraceLine>
        <Tr.TraceIcon>
          <TerminalIcon />
        </Tr.TraceIcon>
        <Tr.TraceTitle>Read 12 requests</Tr.TraceTitle>
        <Tr.TraceDescription>0.4 s</Tr.TraceDescription>
      </Tr.TraceLine>
      <Tr.TraceLine status="running">
        <Tr.TraceTitle>Comparing identities</Tr.TraceTitle>
      </Tr.TraceLine>
      <Tr.TraceLine status="error">
        <Tr.TraceTitle>Not sent: out of scope</Tr.TraceTitle>
      </Tr.TraceLine>
      <Tr.TraceCollapsible defaultOpen>
        <Tr.TraceCollapsibleTrigger>
          <Tr.TraceTitle>3 steps</Tr.TraceTitle>
        </Tr.TraceCollapsibleTrigger>
        <Tr.TraceCollapsibleContent>Step one</Tr.TraceCollapsibleContent>
      </Tr.TraceCollapsible>
    </Tr.Trace>
  ),
}
