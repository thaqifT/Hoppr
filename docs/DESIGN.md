# Design

The interface is an instrument panel, not a dashboard. Cream paper, black hero,
one orange. Everything is squared, hairlines carry meaning, and there is exactly
one authored motion in the whole app. This file records what is built, so a
change can be argued against it.

Source of truth: `apps/desktop/src/app.css`. The tokens below are the `:root`
custom properties, verbatim.

## Palette

| Token | Hex | Role |
|---|---|---|
| `--paper` | `#f4f3ee` | Window ground. Everything sits on it. |
| `--paper-2` | `#eceade` | Card headers, inset fields, tiles — one step down, never a shadow. |
| `--paper-3` | `#e3e0d4` | Off state of a switch, pressed wells. |
| `--ink` | `#131210` | The hero panel and primary type. Near-black, not black. |
| `--ink-soft` | `#35322c` | Body text inside light surfaces. |
| `--mute` | `#7c776c` | Labels, footnotes, secondary rows. |
| `--faint` | `#a6a196` | Skipped checks, disabled glyphs. |
| `--line` | `#d9d5c9` | Hairline inside a surface. |
| `--line-2` | `#c2bdaf` | Hairline that defines an edge — card borders, controls. |
| `--accent` | `#f2661b` | One orange. Primary action, live track, active index, selection. |
| `--accent-ink` | `#fff6f0` | Type on orange. |
| `--green` | `#2f9159` | Passing check, tunnel up, saved. |
| `--amber` | `#a86f16` | A remedy line, a warning inside the hero. |
| `--red` | `#b8402f` | Failure. Only failure. |

Rules that hold the palette together:

- Orange is never decorative. It marks the one action, the live path, or the
  current index. If two things on a screen are orange, one of them is wrong.
- Status is carried by green / amber / red and by the chip dot, never by weight
  alone. Colour is the second signal, not the first.
- On the dark hero, text drops to `#cfcbc0`, `#b6b1a4`, `#9a9589`, `#8e897d`.
  These are the paper tones read against `--ink`; they are not new hues.
- Log surface is `#0e0d0b` — darker than the hero, because it is a terminal, and
  its scrollbar is `#3a3730`.

## Type

Two families, no third.

- `--mono` — `ui-monospace, "SF Mono", "Cascadia Mono", "Roboto Mono", Consolas`.
  Labels, addresses, ports, paths, counters, the log. Anything the machine says.
- `--sans` — `"Inter", -apple-system, "Segoe UI Variable Text", system-ui`.
  Anything the app says to a person: card titles, values, prose.

| Role | Spec |
|---|---|
| Micro label | mono, 9.5 px, uppercase, `letter-spacing: 0.14em`, `--mute` |
| Footer / chip | mono, 9–9.5 px, uppercase, tracking `0.12–0.13em` |
| Card title | sans, 700, 11 px, uppercase, tracking `0.09em` |
| Index (`01`, `02`) | mono, 10 px, `--accent`, tracking `0.06em` |
| Value | sans, 700, 15 px, tracking `-0.015em` |
| Hero address | sans, 700, 30 px, tracking `-0.025em`, breaks anywhere |
| Button | mono, 9–10 px, uppercase, tracking `0.11em` |
| Log | mono, 11 px, line-height 1.65 |

- **Tabular numerals everywhere a number can change.** `font-variant-numeric:
  tabular-nums` on `.mono`, `.num`, tiles, counters. A hop counter that shifts
  its own width is a bug.
- Tracking scales inversely with size: wide on 9 px caps, negative on 30 px
  display. Never one value for both.
- Uppercase is for labels and chrome. Sentences are sentence case.
- Truncated paths use `direction: rtl` with `text-align: left`, so the tail of a
  long path stays visible instead of the head.

## Space and edge

- **1 px hairlines.** `--line` inside a surface, `--line-2` where the border is
  the edge of the object. No 2 px borders, no borders plus shadows.
- **Radius 5 px** on cards and the hero (`--r`), **3 px** on buttons, insets and
  tiles, **999 px** only on chips and switches. Nothing else rounds.
- **No shadows.** Depth is a fill step (`--paper` → `--paper-2` → `--ink`), not
  a blur. If something needs to come forward, it changes colour or gains a
  border.
- Gaps: 14 px between cards, 12 px card padding, 18–20 px window padding,
  8–11 px between fields. Numbers are reused rather than invented per view.
- Two-column grids collapse by content, not by breakpoint theatre. The window is
  resizable and the layout is allowed to be dense.
- Fixed chrome: 56 px header, 34 px footer. The body scrolls, the chrome does
  not.

## Motion

One authored motion, and it means one thing: traffic is moving.

- **Wire track pulse.** A 34 %-wide orange gradient sweeps the 2 px track
  between `:41987` and `:40000`. `2.6 s linear infinite` when tunnelled,
  `0.7 s` while a hop is in flight, static when not tunnelled. It is the only
  looping animation in the app and it is the app's heartbeat.
- **Egress settle.** When the address changes, the hero value runs a 520 ms
  blur-and-fade-in (`filter: blur(7px)` → `0`, opacity `0.35` → `1`). It reads
  as the new address resolving, and it only fires on a real change.
- **Staggered card rise.** A view enters as one sheet: `translateY(7px)` →
  `0` over 260 ms, children delayed `0 / 45 / 80 / 110 ms` so the eye lands on
  the hero first, then the cards.
- **State changes are colour only.** Buttons and switches transition background,
  border and colour over `120–140 ms`, easing `cubic-bezier(0.22, 1, 0.36, 1)`.
  Nothing slides, nothing bounces, nothing scales except a 0.5 px press.
- **Reduced motion is respected.** `@media (prefers-reduced-motion: reduce)`
  collapses every animation and transition to 0.001 ms. No exceptions.

A new animation is a new claim about the app's state. If it does not encode
"moving", "changed" or "arrived", it does not ship.

## Writing

- Labels are the machine's vocabulary: `EGRESS TUNNEL`, `ROTATION COUNTERS`,
  `LIMITS SEEN`. Values are plain.
- Numbers carry units and are never rounded into lies: `1.4 s`, `↑812 KB`,
  `3 tunnels`, `12 of 12 passing`.
- Failures say what happened and what to do: *"WARP handed back the same /64
  after 4.1 s. Press again."* Never "something went wrong".
- No exclamation marks, no encouragement, no emoji.
