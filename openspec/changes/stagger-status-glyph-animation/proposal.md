# Proposal

## Why

Animated status glyphs share one frame counter per kind (agents, subagents, shells), so every working agent, running subagent, and running shell in view steps in lockstep. With several working rows the sidebar pulses as one block, which looks mechanical and makes the rows harder to tell apart at a glance. Users want each row's spinner at its own step.

## What Changes

- New `[ui.status_icons] stagger` (boolean, default `false`). When `true`, every animated status glyph is drawn at a per-row frame offset, so rows show different steps of the same animation.
- The offset comes from a stable identity of what the glyph stands for: the pane for an agent, the workspace for space and workspace rollups, the tab for tab labels, and the subagent or shell id for subagent and shell rows. A row keeps its step across redraws and config reloads, the same agent shows the same step wherever it is drawn, and rows appearing or disappearing do not shift the others.
- Applies everywhere status glyphs are drawn: agent sidebar, spaces sidebar (space rows, agent children, subagent and shell rows), tab labels, collapsed sidebar, mobile view, and endpoint rows. It also covers the `[ui.sidebar.subagents.status_icons]` and `[ui.sidebar.shells.status_icons]` tables.
- No change in timing: frames still advance every `animation_interval_ms`, and animation still repaints only while an animated glyph is on screen.
- With `stagger = false` (the default) the output is identical to today.

## Capabilities

### New Capabilities
- `sidebar/status-glyph-stagger`: per-row frame offsets for animated status glyphs, keyed by the identity the glyph represents.

### Modified Capabilities
<!-- None under openspec/specs/. The status icon animation and the subagent/shell row glyph tables are defined in unarchived changes (`configurable-subagent-shell-glyphs`); this change adds an option on top without altering their requirements. -->

## Impact

- Config: `StatusIconsConfig` in `src/config/model.rs` gains `stagger: bool`; config reference and `docs/next` configuration page.
- Client rendering: the glyph lookups in `src/client/shell.rs` (`StatusIndicators::icon`, `status_icon`, `SubagentRowIcons::icon`, `ShellRowIcons::icon`) take a row key; about fifteen call sites in `agent_sidebar.rs`, `space_agents.rs`, `sidebar.rs`, `tabs.rs`, `mobile.rs`, `endpoint_agents.rs`, and `endpoint_sidebar.rs` pass the identity they already hold.
- TUI presentation only: no server state, API, wire protocol, or endpoint codec changes.
