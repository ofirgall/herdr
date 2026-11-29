# Tasks

## 1. Config model

- [x] 1.1 Add `prefix` (default `""`) and `status_icons` (`running`, `done`, `interrupted`: `Option<StatusIconFrames>`, `animation_interval_ms: Option<u64>`) to `SubagentGlyphsConfig` in `src/config/sidebar.rs`; verify unit tests for defaults, string and array values, empty values counting as unset, and a non-string value rejected
- [x] 1.2 Add `SidebarConfig.shells` (`ShellGlyphsConfig`: `prefix = "$ "`, `status_icons` with `running`, `done`, `failed`, `killed`, `interrupted`, `animation_interval_ms`); verify unit tests for the default prefix, `prefix = ""`, and each state parsing
- [x] 1.3 Add the new keys to `docs/next/website/src/data/config-reference.json` (type `"string or list of strings"` for glyph states, matching `ui.status_icons.*`); verify `python3 scripts/config_reference_check.py` reports no new drift

## 2. Status color tokens

- [x] 2.1 Add the eight status color tokens to `CustomThemeColors` and `ModeThemeColors` (`src/config/theme.rs`), the `Palette` fields, both custom/mode apply paths, and the `subagent_status_color` / `shell_status_color` resolvers (`src/app/state.rs`); verify an `src/app/mod.rs` palette test for unset defaults, shell → subagent fallback, failed/killed defaulting to red, and light/dark overrides
- [x] 2.2 Add the tokens to `config-reference.json` in `theme.custom`, `theme.custom.light`, and `theme.custom.dark`, and describe them next to the `shell` tokens in `configuration.mdx`; verify `python3 scripts/config_reference_check.py` reports no new drift

## 3. Animation clock

- [x] 3.1 Extract the frame/epoch/`drew_animated`/interval logic of `StatusIndicators` (`src/client/shell.rs`) into an `IconAnimation` type that `StatusIndicators` uses; verify existing status icon animation tests pass unchanged
- [x] 3.2 Add resolved subagent and shell row glyph sets (frames + own `IconAnimation`, interval inherited from `[ui.status_icons]` when unset, 16 ms floor) built in `ClientShellConfig::from_config` and `apply_live_config`; chain their `begin_compose`, `tick`, and `next_frame_deadline` into composition, `tick_status_icon_animation`, and `timer_delay`; verify unit tests for interval inheritance, own interval, and no deadline when nothing animated was drawn

## 4. Rendering

- [x] 4.1 Resolve subagent row glyphs (configured state, else agent `working`/`done` via `status_icon`, else `!`) in `subagent_icon`, styled with `subagent_status_color`; verify render tests for a static override, a status color token, unset defaults matching today's output, and an animated running glyph advancing frames
- [x] 4.2 Resolve shell row glyphs (shell state, else subagent state for running/done/interrupted, else today's glyph; `failed`/`killed` default `✗`) in `shell_icon`, styled with `shell_status_color`; verify render tests for shell-over-subagent glyph and color precedence, fallback to the subagent glyph, and distinct failed/killed glyphs
- [x] 4.3 Replace `SHELL_PREFIX` with the configured shell prefix and draw the subagent prefix before the description (no allocation when empty); verify render tests for default `$ `, empty shell prefix, and a custom subagent prefix truncating with its text
- [x] 4.4 Verify live reload: a render test that changes the prefixes, glyphs, and status color tokens through `apply_live_config` and sees the redrawn rows

## 5. Docs

- [x] 5.1 Document `[ui.sidebar.subagents] prefix`, `[ui.sidebar.shells] prefix`, both `status_icons` tables, the fallback chain, and interval inheritance in `docs/next/website/src/content/docs/configuration.mdx` next to the subagent glyph section; verify the TOML example parses with `herdr config check`

## 6. Integration

- [x] 6.1 Run `cargo fmt --check` and `just test`; verify only the failures already present on the branch remain
- [ ] 6.2 Live check in a client with a real subagent and a background shell: animated running glyphs, custom prefixes, status color tokens, and a config reload via prefix+r; verify animation stops repainting when the agent is collapsed
