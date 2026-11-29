# Proposal

## Why

Agent rows take their status glyphs from `[ui.status_icons]` (one glyph or animated frames per state), but the subagent and background shell rows under them cannot be styled the same way: running and done subagents borrow the agent `working`/`done` glyphs, interrupted is a hardcoded `!`, failed or killed shells a hardcoded `✗`, and shells carry a hardcoded `$ ` prefix with no matching marker for subagents. Users who theme the sidebar (for example an animated spinner for working agents) cannot give subagents and shells their own look, or tell the two kinds apart by a glyph of their choice.

## What Changes

- New `prefix` under `[ui.sidebar.subagents]`: text drawn before each subagent row's description, like the shell `$ `. Default: empty (rows unchanged).
- New `[ui.sidebar.shells]` table with `prefix` (default `"$ "`, today's marker); an empty value drops the marker.
- New `[ui.sidebar.subagents.status_icons]` with `running`, `done`, `interrupted`, and new `[ui.sidebar.shells.status_icons]` with `running`, `done`, `failed`, `killed`, `interrupted`. Each takes one glyph or an array of animation frames, exactly like `[ui.status_icons]`, plus an optional `animation_interval_ms`.
- Unset states keep today's glyphs through a fallback chain: shell state → matching subagent state → agent `working`/`done` glyph (or the built-in `!` / `✗`). With no new keys set, the sidebar looks exactly as it does now.
- New per-state color theme tokens for the row status glyphs: `subagent_running`, `subagent_done`, `subagent_interrupted`, `shell_running`, `shell_done`, `shell_failed`, `shell_killed`, `shell_interrupted`, accepted in `[theme.custom]` and its light/dark subtables. Unset tokens keep today's colors: shell state → matching subagent token → the agent `working`/`done` status color, peach for interrupted, red for failed and killed.
- Animated subagent and shell glyphs repaint only while one is on screen, like agent status icons.
- `herdr config check`, the config reference, and `docs/next` cover the new keys. Config reload applies them without reattaching.

## Capabilities

### New Capabilities
- `sidebar/subagent-row-glyphs`: configurable prefixes, per-state (optionally animated) status glyphs, and per-state status glyph color tokens of the subagent and background shell rows in the spaces sidebar.

### Modified Capabilities
<!-- `sidebar/subagent-rows` is still staged in the unarchived `add-subagent-detection` change, not under openspec/specs/; its hardcoded `$ ` prefix and `!`/`✗` icons become the defaults defined here. -->

## Impact

- Config model: `src/config/sidebar.rs` (`SubagentGlyphsConfig` gains `prefix` and `status_icons`; new shells table), reusing `StatusIconFrames` from `src/config/model.rs`.
- Theme: `src/config/theme.rs` (`CustomThemeColors`, `ModeThemeColors`) and `src/app/state.rs` (`Palette` fields, custom/mode apply, resolver methods).
- Client rendering: `src/client/shell/space_agents.rs` (`subagent_icon`, `shell_icon`, `SHELL_PREFIX`), the animation clock in `src/client/shell.rs` / `state.rs` (`timer_delay`, `tick_status_icon_animation`), and live config apply in `src/client/shell/config.rs`.
- TUI presentation only: no server state, API, wire protocol, or endpoint codec changes.
- Docs: `docs/next/website/src/data/config-reference.json` (glyph keys and the eight tokens in all three theme tables), `configuration.mdx`.
