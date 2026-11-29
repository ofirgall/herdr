# Spec Delta

## Purpose

Lets users style the subagent and background shell rows under an agent in the spaces sidebar: a marker before each row's text and per-state status glyphs, optionally animated, configured the same way as agent status icons.

## ADDED Requirements

### Requirement: Subagent row prefix
`[ui.sidebar.subagents] prefix` SHALL be drawn before each subagent row's description (or kind when the description is empty), in the row's text style. The default SHALL be empty, leaving rows as they are today. The prefix SHALL truncate together with the text it leads.

#### Scenario: Default prefix
- **WHEN** `prefix` is unset under `[ui.sidebar.subagents]`
- **THEN** a subagent row SHALL draw its state glyph, a space, and its description with nothing between them

#### Scenario: Custom prefix
- **WHEN** `[ui.sidebar.subagents] prefix = "@ "` is configured
- **THEN** each subagent row SHALL read `<glyph> @ <description>`
- **AND** shell rows SHALL keep their own prefix

### Requirement: Shell row prefix
`[ui.sidebar.shells] prefix` SHALL be drawn before each background shell row's description (or first command line). The default SHALL be `"$ "`; an empty value SHALL draw no marker.

#### Scenario: Default shell prefix
- **WHEN** `[ui.sidebar.shells]` is not configured
- **THEN** a shell row SHALL read `<glyph> $ <description>`

#### Scenario: Prefix removed
- **WHEN** `[ui.sidebar.shells] prefix = ""` is configured
- **THEN** a shell row SHALL read `<glyph> <description>`

### Requirement: Subagent status glyphs
`[ui.sidebar.subagents.status_icons]` SHALL accept `running`, `done`, and `interrupted`, each as one glyph or an array of animation frames, with the same value rules as `[ui.status_icons]`: empty strings and empty arrays SHALL count as unset. A configured state SHALL replace that state's glyph on subagent rows only; its color SHALL come from the status color tokens.

#### Scenario: Static glyph
- **WHEN** `[ui.sidebar.subagents.status_icons] done = "✓"` is configured
- **THEN** done subagent rows SHALL draw `✓`
- **AND** agent rows SHALL keep their own `done` glyph

#### Scenario: Unset states keep today's glyphs
- **WHEN** no subagent status icon is configured
- **THEN** running subagents SHALL draw the agent `working` glyph (including its configured frames), done subagents the agent `done` glyph, and interrupted subagents `!`

#### Scenario: Invalid value
- **WHEN** a subagent status icon is neither a string nor an array of strings
- **THEN** `herdr config check` SHALL report the error and a live reload SHALL keep the previous `ui` settings, as for any invalid `ui` value

### Requirement: Shell status glyphs
`[ui.sidebar.shells.status_icons]` SHALL accept `running`, `done`, `failed`, `killed`, and `interrupted` with the same value rules. An unset shell state SHALL fall back to the subagent glyph of the matching state (`running`, `done`, `interrupted`); unset `failed` and `killed` SHALL draw `✗`.

#### Scenario: Shell falls back to subagent glyph
- **WHEN** `[ui.sidebar.subagents.status_icons] running = "◆"` is configured and the shell `running` glyph is unset
- **THEN** running shell rows SHALL draw `◆`

#### Scenario: Shell overrides subagent glyph
- **WHEN** both the subagent and shell `running` glyphs are configured
- **THEN** running shell rows SHALL draw the shell glyph and running subagent rows the subagent glyph

#### Scenario: Failed and killed apart
- **WHEN** `failed = "✗"` and `killed = "⊘"` are configured
- **THEN** failed shells SHALL draw `✗` and killed shells `⊘`

### Requirement: Animated subagent and shell glyphs
A state configured with more than one frame SHALL cycle its frames every `animation_interval_ms` of its table (values below 16 raised to 16). When unset, the table SHALL use `[ui.status_icons] animation_interval_ms`. Animation SHALL repaint only while an animated glyph is on screen.

#### Scenario: Own interval
- **WHEN** `[ui.sidebar.shells.status_icons] running = ["◐","◓","◑","◒"]` and `animation_interval_ms = 200` are configured
- **THEN** a running shell row SHALL advance one frame every 200 ms

#### Scenario: Inherited interval
- **WHEN** subagent `running` has several frames and its table sets no `animation_interval_ms`
- **THEN** its frames SHALL advance at `[ui.status_icons] animation_interval_ms`

#### Scenario: No animated glyph visible
- **WHEN** the agent is collapsed or no row with an animated glyph is drawn
- **THEN** subagent and shell glyph animation SHALL NOT cause repaints

### Requirement: Subagent status color tokens
The theme tokens `subagent_running`, `subagent_done`, and `subagent_interrupted` SHALL color the status glyph of subagent rows in that state. Unset, running SHALL use the agent working color, done the agent done color, and interrupted peach. They SHALL be accepted in `[theme.custom]` and in its light and dark subtables, the subtable applied after `[theme.custom]`.

#### Scenario: Default colors
- **WHEN** no subagent status color token is set
- **THEN** subagent glyph colors SHALL be the same as today

#### Scenario: Token set
- **WHEN** `[theme.custom] subagent_running = "#e6db74"` is set
- **THEN** running subagent glyphs SHALL draw in `#e6db74`
- **AND** working agent glyphs SHALL keep the agent working color

#### Scenario: Appearance override
- **WHEN** `auto_switch` selects light and `[theme.custom.light] subagent_done` is set
- **THEN** done subagent glyphs SHALL use the light value

### Requirement: Shell status color tokens
The theme tokens `shell_running`, `shell_done`, `shell_failed`, `shell_killed`, and `shell_interrupted` SHALL color the status glyph of shell rows in that state. An unset running, done, or interrupted token SHALL fall back to the matching subagent token, then its default; unset `shell_failed` and `shell_killed` SHALL use red. The same theme tables SHALL accept them.

#### Scenario: Shell falls back to subagent color
- **WHEN** `subagent_running` is set and `shell_running` is not
- **THEN** running shell glyphs SHALL draw in the `subagent_running` color

#### Scenario: Killed apart from failed
- **WHEN** `shell_killed = "#808080"` is set and `shell_failed` is not
- **THEN** killed shell glyphs SHALL draw gray and failed shell glyphs red

#### Scenario: Row text unaffected
- **WHEN** any status color token is set
- **THEN** only the status glyph SHALL change color; descriptions and timing SHALL keep the `subagent`/`shell` text tokens

### Requirement: Live reload of row glyphs
Changes to the subagent and shell prefixes, status glyphs, and status color tokens SHALL apply on config reload without reattaching, and SHALL be client presentation settings: not part of the JSON API, server state, or the client protocol.

#### Scenario: Reload
- **WHEN** the user edits `[ui.sidebar.shells] prefix` and reloads the config
- **THEN** visible shell rows SHALL redraw with the new prefix
