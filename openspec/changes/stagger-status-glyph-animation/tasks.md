# Tasks

## 1. Config

- [x] 1.1 Add `stagger: bool` (default `false`, doc comment) to `StatusIconsConfig` in `src/config/model.rs`; verify unit tests for the default, `stagger = true`, and a non-boolean value rejected
- [x] 1.2 Add `ui.status_icons.stagger` to `docs/next/website/src/data/config-reference.json`; verify `python3 scripts/config_reference_check.py` reports no new drift
- [x] 1.3 Add optional `stagger` to the subagent and shell status_icons tables, inheriting `[ui.status_icons] stagger`; the row type's setting rides on its glyph key so it holds through glyph fallbacks; verify config inheritance tests and a render test covering shells off, subagents only, and shell fallback rows; add both keys to the config reference and docs

## 2. Offset mechanism

- [x] 2.1 Add the glyph key (kind, optional endpoint, id) and an allocation-free FNV-1a offset helper in `src/client/shell.rs`; verify unit tests that the offset is deterministic, differs by kind for the same id, and includes the endpoint
- [x] 2.2 Add `icon_for(status, key)` to `StatusIndicators`, `SubagentRowIcons`, and `ShellRowIcons` (and a keyed `status_icon` variant) applying `(frame + offset) % len` only when `stagger` is on and the glyph has several frames; carry `stagger` into all three on load and live reload; verify unit tests that `stagger = false` matches `icon()` exactly, `true` shifts frames by the offset, static glyphs are unchanged, and `drew_animated` / deadlines behave as before

## 3. Call sites

- [x] 3.1 Agent glyphs keyed by pane: `agent_sidebar.rs`, spaces-sidebar agent children in `space_agents.rs`, collapsed-sidebar agents in `sidebar.rs`, mobile agent entries in `mobile.rs`, endpoint agent rows in `endpoint_agents.rs` (with endpoint); verify render tests that two working agents differ under `stagger = true`, match under `false`, and one agent shows the same frame in the agent sidebar and as a spaces child
- [x] 3.2 Workspace and tab glyphs: space rows and rollups in `sidebar.rs`, `mobile.rs`, `endpoint_sidebar.rs` keyed by workspace (and endpoint); tab labels in `tabs.rs` keyed by tab; verify render tests for two spaces and two tabs differing under `stagger = true`
- [x] 3.3 Subagent and shell rows in `space_agents.rs` keyed by subagent / shell id, including the fallbacks to agent glyphs; verify render tests that two running subagents and two running shells differ under `stagger = true`, and that a new subagent does not change the existing rows' frames

## 4. Docs

- [x] 4.1 Document `stagger` in the status icons section of `docs/next/website/src/content/docs/configuration.mdx` (what is keyed by what, default off); verify the example parses with `herdr config check`

## 5. Integration

- [x] 5.1 Run `cargo fmt --check` and `just test`; verify only failures already present on the branch remain
- [ ] 5.2 Live check with several working agents, subagents, and shells: staggered with `stagger = true`, synced with `false`, toggled through prefix+r; verify no extra repaints when nothing animated is on screen
