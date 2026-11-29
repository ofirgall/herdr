# Spec Delta

## Purpose

Lets users desynchronize animated status glyphs so each agent, subagent, shell, tab, or space shows its own step of the animation instead of every row moving in lockstep.

## ADDED Requirements

### Requirement: Stagger option
`[ui.status_icons] stagger` SHALL accept a boolean and default to `false`. When `false`, every animated status glyph SHALL show the same frame as today. A non-boolean value SHALL be reported by `herdr config check`, and a live reload SHALL keep the previous `ui` settings, as for any invalid `ui` value.

#### Scenario: Default synced
- **WHEN** `stagger` is unset
- **THEN** two working agents with an animated `working` glyph SHALL show the same frame at every moment

#### Scenario: Invalid value
- **WHEN** `stagger = "yes"` is configured
- **THEN** `herdr config check` SHALL report the error

### Requirement: Per-type override
`[ui.sidebar.subagents.status_icons]` and `[ui.sidebar.shells.status_icons]` SHALL accept an optional boolean `stagger`. When unset, rows of that type SHALL follow `[ui.status_icons] stagger`; when set, it SHALL decide whether rows of that type stagger, including when their glyph falls back to another table (a shell row drawing the subagent or agent glyph). Agent, workspace and tab glyphs SHALL follow `[ui.status_icons] stagger`.

#### Scenario: Shells kept in sync
- **WHEN** `[ui.status_icons] stagger = true` and `[ui.sidebar.shells.status_icons] stagger = false`
- **THEN** running subagent rows SHALL show their own steps and running shell rows SHALL all show the shared frame

#### Scenario: Fallback keeps the row setting
- **WHEN** the shells table sets no `running` glyph and sets `stagger = false`, while subagents stagger
- **THEN** running shell rows SHALL draw the subagent spinner at the shared frame

#### Scenario: Only one type staggered
- **WHEN** `[ui.status_icons] stagger = false` and `[ui.sidebar.subagents.status_icons] stagger = true`
- **THEN** only subagent rows SHALL show their own steps

### Requirement: Per-row frame offset
When `stagger = true`, an animated status glyph SHALL be drawn at frame `(shared frame + offset) mod frame count`, where the offset is derived deterministically from the identity the glyph represents. Frames SHALL still advance every `animation_interval_ms` of the table that supplies the glyph.

#### Scenario: Rows at different steps
- **WHEN** `stagger = true` and several agents are working with a multi-frame `working` glyph
- **THEN** agents whose identities give different offsets SHALL show different frames at the same moment
- **AND** each agent's glyph SHALL advance one frame per interval

#### Scenario: Static glyphs unaffected
- **WHEN** `stagger = true` and a state's glyph has one frame
- **THEN** that glyph SHALL be drawn unchanged

### Requirement: Identity keys
The offset SHALL be keyed by: the pane for agent glyphs (agent sidebar rows, spaces-sidebar agent children, collapsed and mobile agent entries, endpoint agent rows), the workspace for space and workspace rollup glyphs, the tab for tab-label glyphs, and the subagent or shell id for subagent and shell rows. Where rows from several servers can share an id, the server endpoint SHALL be part of the key.

#### Scenario: Same agent, same step everywhere
- **WHEN** `stagger = true` and an agent is drawn both as an agent-sidebar row and as a spaces-sidebar child
- **THEN** both glyphs SHALL show the same frame at the same moment

#### Scenario: Subagent and shell rows
- **WHEN** `stagger = true` and an agent has two running subagents with a multi-frame `running` glyph
- **THEN** each subagent row's glyph SHALL use an offset from its own subagent id

### Requirement: Stable offsets
A row's offset SHALL depend only on its identity, so it SHALL be unchanged across redraws, config reloads, reattaching, and other rows appearing or disappearing.

#### Scenario: New row does not shift others
- **WHEN** `stagger = true` and a new subagent starts under an agent
- **THEN** the frames of the existing subagent rows SHALL continue from where they were

#### Scenario: Reload keeps steps
- **WHEN** the config is reloaded without changing glyphs or intervals
- **THEN** each row's offset SHALL be the same as before the reload

### Requirement: Animation cost unchanged
Staggering SHALL NOT add timers or repaints: animation SHALL repaint only while an animated glyph is on screen, at the same intervals as with `stagger = false`, and the per-glyph cost SHALL stay a constant-time lookup without allocation.

#### Scenario: Nothing animated on screen
- **WHEN** `stagger = true` and no animated glyph is drawn
- **THEN** no animation repaint SHALL be scheduled
