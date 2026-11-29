# Design

## Context

- Three animation clocks exist (`src/client/shell.rs`): `StatusIndicators` for agent glyphs (`[ui.status_icons]`) and `SubagentRowIcons` / `ShellRowIcons` for the row tables, each wrapping an `IconAnimation` with one shared `frame()`. Lookups (`StatusIndicators::icon(status)`, `status_icon(status, indicators)`, `SubagentRowIcons::icon(state)`, `ShellRowIcons::icon(state)`) take no row identity.
- About fifteen call sites draw agent glyphs (`agent_sidebar.rs`, `space_agents.rs`, `sidebar.rs` space rows and collapsed sidebar, `tabs.rs`, `mobile.rs`, `endpoint_agents.rs`, `endpoint_sidebar.rs`); each already holds the pane, workspace, or tab it draws, and subagent/shell rows hold `PaneSubagentInfo.id` / `PaneBackgroundShellInfo.id`.
- These loops are pane-scaled render paths (CLAUDE.md multiplicative performance rules): per-glyph work must stay scalar.

## Goals / Non-Goals

**Goals:**
- One mechanism for all three clocks and every call site; `stagger = false` produces byte-identical frames.

**Non-Goals:**
- Random or time-varying offsets, or offsets that spread rows evenly across the frame count (that would depend on which rows exist and shift when one appears).

## Decisions

- **Row key type.** Introduce `GlyphKey<'a>` (or simply pass `&str` plus an optional endpoint `&str`) to the lookups: `icon_for(status, key)` beside the existing `icon(status)`, which becomes `icon_for(status, GlyphKey::NONE)` internally. Keeping `icon` avoids touching call sites where staggering is meaningless (tests, previews) and keeps the diff reviewable.
- **Offset function.** FNV-1a 64-bit over the key bytes (endpoint, a separator byte, then the id), computed at draw time: frame = `(clock.frame() + hash) % frames.len()`. FNV is a few lines, allocation-free, and stable across runs and platforms; `std`'s `DefaultHasher` is randomly seeded per process, which would change steps on every reattach. Alternative: cache offsets per row in a map — rejected; a map lookup costs more than hashing a short id and needs invalidation.
- **Kind namespace.** The key includes a kind byte (agent, workspace, tab, subagent, shell) so a tab and a pane that happen to share an id string do not move together.
- **Where `stagger` lives.** `StatusIconsConfig.stagger` (serde default `false`), copied into each of the three resolved glyph sets on load and live reload; the row tables read the same flag. Alternative: a separate top-level `[ui.animation]` table — rejected as a new section for one boolean next to the existing interval.
- **Per-type override.** The subagent and shell tables take `stagger: Option<bool>`, inheriting `[ui.status_icons] stagger` like `animation_interval_ms` inherits its interval. The row's resolved setting rides on its `GlyphKey` (`with_stagger`) and wins over the setting of whichever table supplies the glyph, so a shell row falling back to the subagent or agent spinner still follows the shell setting. Shell rows use their shell key through those fallbacks too.
- **Endpoint in the key.** Endpoint agent rows and endpoint sidebars include the endpoint id, since pane ids from different servers can collide; local rows use the active endpoint id so the same agent matches between the agent sidebar and spaces children.

## Risks / Trade-offs

- [Hash collisions mod a small frame count put some rows on the same step] → expected and harmless; with 8–20 frames most visible rows differ.
- [Fifteen call sites to thread a key through] → mechanical; each site already has the id in scope. A test per surface asserts two rows differ under `stagger = true` and match under `false`.
- [Tab label glyphs use the tab's aggregated status; staggering by tab means a tab and its agent row can show different steps] → intended: the tab is its own identity.

## Migration Plan

Additive key, default off; no migration. Older binaries ignore the unknown key.
