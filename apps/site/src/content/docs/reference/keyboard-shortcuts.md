---
title: Keyboard shortcuts
description: Default shortcuts of the Rawbyte window on Windows, Linux and macOS, how to change them, and the presets for Burp and Caido.
section: Reference
order: 7
---

These are the default shortcuts. The tables are generated from the action list in the source code.

## All shortcuts

:::filter shortcuts

### Window and areas

| Action                         | Windows and Linux | macOS           | Where    |
| ------------------------------ | ----------------- | --------------- | -------- |
| Open Traffic                   | `Ctrl+1`          | `Cmd+1`         | Anywhere |
| Open Replay                    | `Ctrl+2`          | `Cmd+2`         | Anywhere |
| Open Map                       | `Ctrl+3`          | `Cmd+3`         | Anywhere |
| Open Identities                | `Ctrl+4`          | `Cmd+4`         | Anywhere |
| Open Fuzz                      | `Ctrl+5`          | `Cmd+5`         | Anywhere |
| Open Scanner                   | `Ctrl+6`          | `Cmd+6`         | Anywhere |
| Open Flows                     | `Ctrl+7`          | `Cmd+7`         | Anywhere |
| Open Rules                     | `Ctrl+8`          | `Cmd+8`         | Anywhere |
| Open Findings                  | `Ctrl+9`          | `Cmd+9`         | Anywhere |
| Open Settings                  | `Ctrl+,`          | `Cmd+,`         | Anywhere |
| Command palette                | `Ctrl+K`          | `Cmd+K`         | Anywhere |
| Collapse or expand the sidebar | `Ctrl+B`          | `Cmd+B`         | Anywhere |
| Show or hide the agent         | `Ctrl+J`          | `Cmd+J`         | Anywhere |
| New tab                        | `Ctrl+T`          | `Cmd+T`         | Anywhere |
| Close tab                      | `Ctrl+W`          | `Cmd+W`         | Anywhere |
| Next tab                       | `Ctrl+Page Down`  | `Cmd+Page Down` | Anywhere |
| Previous tab                   | `Ctrl+Page Up`    | `Cmd+Page Up`   | Anywhere |
| Go to the next pane            | `F6`              | `F6`            | Anywhere |

### Work with traffic

| Action                   | Windows and Linux                                            | macOS           | Where                  |
| ------------------------ | ------------------------------------------------------------ | --------------- | ---------------------- |
| Search the whole project | `Ctrl+Shift+F`                                               | `Cmd+Shift+F`   | Anywhere               |
| Undo                     | `Ctrl+Z`                                                     | `Cmd+Z`         | Not while typing       |
| Redo                     | `Ctrl+Shift+Z`                                               | `Cmd+Shift+Z`   | Not while typing       |
| Stop all target traffic  | `Ctrl+Shift+Backspace` on Windows, `Ctrl+Shift+Esc` on Linux | `Cmd+Shift+Esc` | Anywhere               |
| Focus the query bar      | `/`                                                          | `/`             | Not while typing       |
| Compare selected         | `Ctrl+Shift+C`                                               | `Cmd+Shift+C`   | Anywhere               |
| Send to Replay           | `Ctrl+R`                                                     | `Cmd+R`         | Anywhere               |
| Send to Fuzz             | `Ctrl+I`                                                     | `Cmd+I`         | Anywhere               |
| Turn intercept on or off | `Ctrl+Shift+I`                                               | `Cmd+Shift+I`   | Anywhere               |
| Forward                  | `F`                                                          | `F`             | In the intercept queue |
| Drop                     | `D`                                                          | `D`             | In the intercept queue |
| Find in message          | `Ctrl+F`                                                     | `Cmd+F`         | Anywhere               |
| Save as evidence         | `Ctrl+E`                                                     | `Cmd+E`         | Anywhere               |
| Send                     | `Ctrl+Enter`                                                 | `Cmd+Enter`     | Anywhere               |

:::

Windows keeps `Ctrl+Shift+Esc` for the Task Manager. That is why Stop has another shortcut there.

## Change a shortcut

Open [Settings](/docs/reference/settings/) and choose **Shortcuts**. Rawbyte refuses:

- a combination that another action uses
- combinations that the system keeps for itself
- keys that type text, where they would get in the way of writing

The shortcut for Stop can be changed but not removed.

## Presets, import and export

If you come from another tool, choose the Burp or Caido preset in the same place.

You can also export your shortcuts to a file and import them on another computer. Rawbyte shows conflicts before it applies an import.
