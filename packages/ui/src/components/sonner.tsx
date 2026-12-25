import {
  CheckCircleIcon,
  InfoIcon,
  SpinnerIcon,
  WarningIcon,
  XCircleIcon,
} from "@phosphor-icons/react"
import { Toaster as Sonner, type ToasterProps } from "sonner"

import { useTheme } from "@rawbyte/ui/components/theme-provider"

function Toaster(props: ToasterProps) {
  const { theme } = useTheme()

  return (
    <Sonner
      theme={theme}
      className="toaster group font-mono!"
      icons={{
        success: <CheckCircleIcon className="size-4 text-success" />,
        info: <InfoIcon className="size-4 text-info" />,
        warning: <WarningIcon className="size-4 text-warning" />,
        error: <XCircleIcon className="size-4 text-destructive" />,
        loading: <SpinnerIcon className="size-4 animate-spin" />,
      }}
      style={{
        "--normal-bg": "var(--popover)",
        "--normal-text": "var(--popover-foreground)",
        "--normal-border": "var(--border)",
        "--border-radius": "0px",
      }}
      toastOptions={{
        classNames: {
          toast:
            "text-xs! shadow-none! focus-visible:ring-2! focus-visible:ring-ring!",
          title: "font-medium!",
          description: "text-muted-foreground!",
          actionButton:
            "rounded-none! focus-visible:ring-2! focus-visible:ring-ring!",
          cancelButton:
            "rounded-none! focus-visible:ring-2! focus-visible:ring-ring!",
          closeButton:
            "rounded-none! focus-visible:ring-2! focus-visible:ring-ring!",
        },
      }}
      {...props}
    />
  )
}

export { Toaster }
