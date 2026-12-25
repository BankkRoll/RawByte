---
title: Design and accessibility
description: How the Rawbyte window is designed for long work, keyboard use, screen readers, zoom and contrast, and where its limits are.
section: Project
order: 5
nav: Accessibility
---

This page describes the choices behind the interface, what it does for accessibility, and where its limits are.

## Made for long sessions

Testing means hours in dense tables. The window is therefore quiet: a dark theme by default, one accent color, square corners and little motion. Dark, light and system themes are available, and compact or comfortable rows.

The text uses Geist Mono, a font in which all characters have the same width. Similar characters such as `0` and `O`, or `1` and `l`, are easy to tell apart.

## What you can rely on

| Topic    | How it is handled                                                                    |
| -------- | ------------------------------------------------------------------------------------ |
| Contrast | At least 4.5 to 1 for text and 3 to 1 for controls, as WCAG AA asks                  |
| Color    | A state always has a text or an icon as well                                         |
| Keyboard | A visible focus, a link that skips to the workspace, and a palette with every action |
| Zoom     | The layout adapts up to 200 percent                                                  |
| Motion   | Short, and reduced when your system asks for it                                      |
| Reasons  | An unavailable action says why                                                       |

## Work without a mouse

- `Ctrl+K`, or `Cmd+K` on macOS, finds every action by its name.
- `F6` goes to the next pane.
- The outline of the [map](/docs/workbench/map/) and the text form of a [flow](/docs/workbench/flows/) offer everything that their pictures do.
- Every shortcut can be changed. See [Keyboard shortcuts](/docs/reference/keyboard-shortcuts/).

## Screen readers

Tables, buttons and messages have names for screen readers such as NVDA, VoiceOver and Orca. New rows are not read out one by one, because a busy test would never be silent.

## Limits

- The interface is available in English only.
- Content from a target is shown as it is. A page without good structure stays hard to read.
- Automatic checks find only a part of the problems.

If something does not work for you, please [open an issue](https://github.com/BankkRoll/RawByte/issues). Say which system and which assistive technology you use.
