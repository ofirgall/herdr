# Design

## Context

- Subagent and shell rows are drawn client-side in `src/client/shell/space_agents.rs`. `subagent_icon` maps running/done to the agent `Working`/`Done` glyph through `status_icon(.., &config.status_indicators)` and hardcodes `!` for interrupted; `shell_icon` reuses `subagent_icon` and hardcodes `✗` for failed/killed; `SHELL_PREFIX = "$ "` is a constant.
- Agent status icons are `StatusIconsConfig` (`src/config/model.rs`): per-state `Option<StatusIconFrames>` (string or array, empties dropped) plus `animation_interval_ms`. `StatusIndicators` (`src/client/shell.rs`) owns the animation clock: a frame counter, an epoch, and a `drew_animated` cell reset in `begin_compose` so animation repaints only while an animated glyph is visible. `ClientShellState::timer_delay` and `tick_status_icon_animation` drive it.
- `[ui.sidebar.subagents]` (`SubagentGlyphsConfig`) already exists with `history_icon`, `expanded_icon`, `collapsed_icon`, and is fitted into `SubagentGlyphs` on config load and live reload.
- Rendering is in a pane-scaled loop; lookups must stay scalar (no allocation beyond what rows already do).

## Goals / Non-Goals

**Goals:**
- One value grammar for every status glyph (reuse `StatusIconFrames`), so `[ui.status_icons]` knowledge transfers.
- Zero visual change with no new keys set, including the existing behavior that running subagents animate with the agent `working` frames.

**Non-Goals:**
- Per-agent-kind overrides (no `rows_by_agent`-style tables).
- Fitting prefixes or status glyphs to a fixed width: like `[ui.status_icons]`, a wide glyph shifts the text, which users control.

## Decisions

- **Config shape.** Extend `SubagentGlyphsConfig` with `prefix: String` (default `""`) and `status_icons: SubagentStatusIconsConfig { running, done, interrupted, animation_interval_ms: Option<u64> }`. Add `SidebarConfig.shells: ShellGlyphsConfig { prefix: String = "$ ", status_icons: ShellStatusIconsConfig { running, done, failed, killed, interrupted, animation_interval_ms } }`. Alternative considered: one shared `[ui.sidebar.row_status_icons]` keyed by `subagent_running`, `shell_failed`… — rejected: flat names drift from the `[ui.status_icons]` shape the user already knows, and the subagent table already exists.
- **Interval inheritance.** `animation_interval_ms` is `Option`; `None` resolves to `[ui.status_icons]`'s interval at load time, with the same 16 ms floor. Keeps "set once, everything animates alike" while allowing a slower shell spinner.
- **Animation clock.** Extract the clock half of `StatusIndicators` (frame, epoch, `drew_animated`, interval; `begin_compose`, `tick`, `next_frame_deadline`) into a small `IconAnimation` type. `StatusIndicators` keeps its own; new `RowStatusIcons` values for subagents and shells each hold their resolved frames plus an `IconAnimation`. `begin_compose`, `tick_status_icon_animation`, and `timer_delay` chain all three. Alternative: drive row glyphs from the agent clock — rejected because per-table intervals would be impossible, and a shared frame counter with different intervals would jump frames.
- **Fallback resolution.** At draw time: shell state → shell frames; else subagent frames of the mapped state (running/done/interrupted; failed/killed skip this step); else today's glyph — agent `Working`/`Done` via `status_icon` (so the agent clock still animates it) or the built-in `!`/`✗`. Whichever clock supplied the glyph records `drew_animated`, so only that clock repaints.
- **Status colors as theme tokens.** Eight `Option<Color>` palette fields (`subagent_running`, `subagent_done`, `subagent_interrupted`, `shell_running`, `shell_done`, `shell_failed`, `shell_killed`, `shell_interrupted`) parsed from `CustomThemeColors` and `ModeThemeColors` like the `shell`/`subagent` tokens, with resolvers `Palette::subagent_status_color(SubagentStatus)` and `Palette::shell_status_color(BackgroundShellStatus)` that encode the fallback chain (shell → subagent → `status_color(Working|Done)` / `peach` / `red`). `subagent_icon` and `shell_icon` take their style from these instead of the inline colors. Alternative considered: a `colors` subtable under `[ui.sidebar.subagents]` like `[ui.tab_status.colors]` — rejected: these are theme colors that should follow `auto_switch` light/dark, which only theme tokens do, and the neighbouring `subagent`/`shell` text colors are already tokens.
- **Prefix rendering.** Prefix is concatenated before the primary text (as `SHELL_PREFIX` is today) and truncated with it. Built from config once per load; per-row cost stays one `format!`, which the shell path already does. For subagents, skip the `format!` when the prefix is empty.
- **Live reload.** Built in `ClientShellConfig::from_config` and `apply_live_config` alongside `subagent_glyphs`, under the existing `ui` invalid-section guard.

## Risks / Trade-offs

- [Three animation clocks → extra wakeups] → each clock is idle unless it drew an animated glyph in the last compose; `timer_delay` takes the earliest deadline, so wakeups are bounded by the fastest visible animation.
- [Fallback to agent `working` frames means a subagent table's interval does not apply to inherited frames] → documented: an inherited glyph animates with the table it came from.
- [Config reference checker must understand the new nested tables] → follow the `ui.status_icons.*` entries' `"string or list of strings"` type; run `scripts/config_reference_check.py`.

## Migration Plan

Additive keys with defaults reproducing current output; no migration. Rollback is removing the keys (older binaries ignore them, as verified for the previous glyph keys).
