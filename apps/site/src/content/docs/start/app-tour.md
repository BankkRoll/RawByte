---
title: A tour of the app window
description: What each part of the Rawbyte window shows, how to arrange your workspace, and how to find any action quickly.
section: Start
order: 9
nav: Tour of the window
---

This page shows you around the window, so that you know where to look. The areas themselves have their own pages under **Workbench**.

## The welcome screen

At the first start, Rawbyte asks a few questions before it shows the window:

| Step        | What you decide                                                                                             |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| Terms       | Whether you accept the [terms of service](/terms/) and the [privacy policy](/privacy/)                      |
| You         | The name that an AI should use for you, which is optional, and the theme                                    |
| AI          | An API key, a local model, your local Claude Code or Codex install, or **Not now**. You enter no key here   |
| Permissions | What an agent may do in new conversations: **Watch**, **Ask** or **Auto in scope**. Only if you chose an AI |

The last step sums up your answers and links to these pages. You can change every answer later in the settings. Rawbyte asks for no account, and it sets up no proxy and no certificate until you need them.

## The five parts

| Part       | Where  | What it shows                                                                                               |
| ---------- | ------ | ----------------------------------------------------------------------------------------------------------- |
| Top bar    | Top    | The sidebar button, scope, proxy, active identity, model, waiting approvals, the action search and **Stop** |
| Sidebar    | Left   | The open project in the first row, then the areas of the workbench                                          |
| Workspace  | Center | Open areas as tabs, in up to four panes                                                                     |
| Side panel | Right  | **Agent**, **Notes** and **Details**                                                                        |
| Bottom bar | Bottom | Running jobs, request rate, callbacks, storage and errors                                                   |

Three signals in the top bar deserve attention:

- **The scope badge** shows how many targets are in scope and how much time is left. It turns amber one day before the scope expires, and red afterwards.
- **Approvals** counts the conversations that wait for your decision.
- **Stop** turns solid red while target traffic is active. One press ends it. Rawbyte then shows a summary, and you can resume.

## Areas

| Group          | Areas                                                                                                                               |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Look           | [Traffic](/docs/workbench/traffic/), [Map](/docs/workbench/map/), [Coverage](/docs/workbench/coverage/)                             |
| Test by hand   | [Replay](/docs/workbench/replay/), [Identities](/docs/workbench/identities/), [Rules](/docs/workbench/rules/)                       |
| Test in series | [Fuzz](/docs/workbench/fuzz/), [Scanner](/docs/workbench/scanner/), [Flows](/docs/workbench/flows/), [Packs](/docs/packs/overview/) |
| Prove          | [Findings](/docs/workbench/findings/)                                                                                               |
| Under **More** | [Callbacks](/docs/workbench/callbacks/), [Browser](/docs/workbench/browser/), [Decoder](/docs/workbench/decoder/)                   |

**Intercept** is a tab inside Traffic, and the **Access matrix** is a tab inside Identities. Settings are at the end of the sidebar.

## Arrange your workspace

- Open an area from the sidebar, with a shortcut, or from the command palette.
- Drag a tab to another pane, or choose **Split right** or **Split down**. Traffic on the left and Replay on the right is a good start.
- Drag the line between two panes to change their size. Double-click it to reset the size.
- Make room with the sidebar button in the top bar. It collapses the sidebar to icons, and so does `Ctrl+B`, or `Cmd+B` on macOS. **Show or hide the sidebar** in the command palette hides it completely.
- Rawbyte remembers the arrangement for each project.

## Find any action

Press `Ctrl+K`, or `Cmd+K` on macOS, and type what you want to do. The command palette knows every action, its shortcut and whether you can use it now.

An action that is not available gives its reason instead of only turning gray, for example:

```text
Only one tab is open here.
```

[Keyboard shortcuts](/docs/reference/keyboard-shortcuts/) has the full list. You can change every one of them.

## Make it yours

Under **Settings**, then **Appearance**, choose the dark, light or system theme, and compact or comfortable rows. You can also set the font size, zoom and motion.

The window can shrink to 960 by 600. When it gets narrower, the side panel lies over the workspace instead of beside it. Below 1050 pixels the sidebar shows icons only, and its button opens it with names over the workspace. `Esc` closes it. `F6` moves between panes. More is in [Design and accessibility](/docs/project/design-and-accessibility/).

## Messages you will meet

| Message                 | Meaning                                                                                      |
| ----------------------- | -------------------------------------------------------------------------------------------- |
| **Blocked by scope**    | A target was not contacted. The message names the rule and offers **Edit scope**             |
| **Approval needed**     | An action waits for you, with its exact target, identity and risk                            |
| **Rate limited**        | Rawbyte waits because of a limit, and says when it goes on                                   |
| **Content is isolated** | You see a page without its scripts and network access. **Show raw bytes** opens the original |
| **Low storage**         | The disk is almost full. The message says whether capture goes on                            |

[Troubleshooting](/docs/guides/troubleshooting/) lists more of them with their fixes.
