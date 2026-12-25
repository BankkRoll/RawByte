import { fill } from "./fill.ts"

/** English text of the first start. Keys name where the text appears. */
const welcomeText = {
  label: "Welcome",
  step: "Step {current} of {total}",
  back: "Back",
  continue: "Continue",
  saveFailed:
    "Your answers could not be saved. You can go on, but Rawbyte asks again at the next start.",

  "terms.title": "Welcome to Rawbyte",
  "terms.text":
    "A workbench for authorized security testing. It runs on your computer, needs no account and sends no usage data.",
  "terms.duty":
    "Test only systems that you have permission to test. Rawbyte comes without a warranty, and you are responsible for how you use it.",
  "terms.read": "Please read both documents:",
  "terms.accept":
    "I have read and accept the terms of service and the privacy policy.",
  "terms.license": "Accepting them adds no condition to the software license.",
  "terms.required": "Accept both documents to continue.",
  "terms.version": "Version of {date}",
  "renewal.title": "The documents have changed",
  "renewal.text":
    "There is a new version of the terms of service or the privacy policy. Your projects and settings stay as they are.",

  "you.title": "You",
  "you.name": "What should the AI call you?",
  "you.namePlaceholder": "Optional",
  "you.nameText":
    "Kept on this computer. When you use an AI provider, the name is part of the requests that you make to it, and goes nowhere else.",
  "you.theme": "Theme",

  "ai.title": "Connect an AI",
  "ai.text":
    "Everything except the agent works without one. You can change this at any time.",
  "ai.next": "You enter keys and choose a model in the settings, not here.",
  "ai.later": "Not now",
  "ai.laterText": "Use Rawbyte by hand. The AI settings stay open to you.",

  "mode.title": "What may the agent do?",
  "mode.text": "New conversations start with this. You can change it in each.",

  "ready.title": "Ready",
  "ready.titleNamed": "Ready, {name}",
  "ready.text": "This is what you chose. Go back to change it.",
  "ready.name": "Name for the AI",
  "ready.noName": "None",
  "ready.theme": "Theme",
  "ready.ai": "AI",
  "ready.mode": "Agent",
  "ready.docs": "Good places to start",
  "ready.open": "Open Rawbyte",
  "ready.setUp": "Open AI settings",

  "page.terms": "Terms of service",
  "page.privacy": "Privacy policy",
  "page.first_test": "Run your first test",
  "page.https_capture": "Set up HTTPS capture",
  "page.connect_ai": "Connect an AI provider",
  "page.outside": "{name}, opens in your browser",
  "page.notOpened": "Your browser did not open. The address is:",
  "page.copy": "Copy address",
  "page.copied": "Copied",
  "page.copyFailed": "Not copied",
} as const

/** Names one text of the first start. */
export type WelcomeTextKey = keyof typeof welcomeText

/**
 * Returns text of the first start.
 *
 * @example w("step", { current: 1, total: 5 })
 */
export function w(
  key: WelcomeTextKey,
  values: Readonly<Record<string, string | number>> = {}
): string {
  return fill(welcomeText[key], values)
}
