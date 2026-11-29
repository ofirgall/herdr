use std::collections::{HashMap, HashSet, VecDeque};

mod actions;
mod agent_sidebar;
mod aggregate_navigation;
mod machine_diagnostics;
mod workspace_navigation;
use workspace_navigation::{PendingWorkspaceHighlight, WorkspaceNavigationTarget};
mod composition;
mod config;
mod context_menu;
mod copy_mode;
mod endpoint_agent_state;
mod endpoint_agents;
mod endpoint_navigation;
mod endpoint_notices;
mod endpoint_sidebar;
mod endpoints;
pub(super) use endpoints::*;
mod global_menu;
mod graphics;
mod input;
mod input_source;
mod link_hover;
mod mobile;
mod mouse;
mod notification_policy;
mod notifications;
mod overlay_input;
mod preferences;
mod pull_request_sidebar;
mod render;
mod scroll;
mod settings;
mod space_agents;
mod state;
mod subagent_timing;
mod surface_patch;
mod text_editor;
mod word_selection;
mod worktrees;
use text_editor::TextEditor;
use word_selection::ClientWordSelection;

pub(in crate::client::shell) use render::sidebar;
pub(crate) use state::*;
#[cfg(test)]
pub(super) use surface_patch::apply_composed_surface_patch;
pub(super) use surface_patch::{ClientComposedSurfacePatch, ClientPaneSurfacePatchOutcome};

use crossterm::event::KeyCode;
#[cfg(test)]
use crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthStr;

use super::endpoint::{ClientEndpointId, ClientEndpointStatus, SavedSshEndpoint};
use crate::app::state::Palette;
use crate::config::{
    Config, LiveKeybindConfig, SidebarCollapsedModeConfig, SpacesSidebarConfig,
    TabBarPositionConfig,
};
use crate::protocol::{
    ClientMessage, ClientMousePosition, ClientPaneInputEvent, ClientShellSnapshot, ClientShellTab,
    ClientShellWorkspace, ClientSurfaceSize, FrameData, PaneSurfaceFrame, SemanticNotification,
    SemanticNotificationKind, SemanticNotificationSound,
};
#[cfg(test)]
use crate::raw_input::RawInputEvent;

fn target_event_message(target: ClientInputTarget, event: ClientPaneInputEvent) -> ClientMessage {
    match target {
        ClientInputTarget::Pane(pane_id) => ClientMessage::ClientShellPaneInput {
            pane_id,
            events: vec![event],
        },
        ClientInputTarget::Popup(terminal_id) => ClientMessage::ClientShellPopupInput {
            terminal_id,
            events: vec![event],
        },
    }
}

fn push_target_event(
    target: ClientInputTarget,
    event: ClientPaneInputEvent,
    outcome: &mut ClientShellInput,
) {
    match target {
        ClientInputTarget::Pane(pane_id) => {
            if let Some(ClientMessage::ClientShellPaneInput {
                pane_id: pending_pane,
                events,
            }) = outcome.requests.last_mut()
            {
                if *pending_pane == pane_id {
                    events.push(event);
                    return;
                }
            }
            outcome.requests.push(target_event_message(
                ClientInputTarget::Pane(pane_id),
                event,
            ));
        }
        ClientInputTarget::Popup(terminal_id) => {
            if let Some(ClientMessage::ClientShellPopupInput {
                terminal_id: pending_terminal,
                events,
            }) = outcome.requests.last_mut()
            {
                if *pending_terminal == terminal_id {
                    events.push(event);
                    return;
                }
            }
            outcome.requests.push(target_event_message(
                ClientInputTarget::Popup(terminal_id),
                event,
            ));
        }
    }
}

fn contains(rect: Rect, point: (u16, u16)) -> bool {
    rect.width > 0
        && rect.height > 0
        && point.0 >= rect.x
        && point.0 < rect.right()
        && point.1 >= rect.y
        && point.1 < rect.bottom()
}

fn pane_surface_topology_signature(surface: &PaneSurfaceFrame) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    fn write(hash: &mut u64, bytes: &[u8]) {
        for byte in bytes {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(PRIME);
        }
        *hash ^= 0xff;
        *hash = hash.wrapping_mul(PRIME);
    }

    let mut pane_ids = surface
        .panes
        .iter()
        .map(|pane| pane.pane_id.as_bytes())
        .collect::<Vec<_>>();
    pane_ids.sort_unstable();
    let mut hash = OFFSET;
    for pane_id in pane_ids {
        write(&mut hash, pane_id);
    }
    let mut splits = surface.splits.iter().collect::<Vec<_>>();
    splits.sort_by(|left, right| left.path.cmp(&right.path));
    for split in splits {
        write(
            &mut hash,
            &[match split.direction {
                crate::protocol::PaneSurfaceSplitDirection::Horizontal => 0,
                crate::protocol::PaneSurfaceSplitDirection::Vertical => 1,
            }],
        );
        write(
            &mut hash,
            &split
                .path
                .iter()
                .map(|right| u8::from(*right))
                .collect::<Vec<_>>(),
        );
    }
    hash
}

/// The clock of one set of animated glyphs: a frame counter advanced from an
/// epoch at a fixed interval, running only while the last composed screen
/// drew an animated glyph from its set.
#[derive(Debug, Clone)]
pub(crate) struct IconAnimation {
    frame: u64,
    interval: std::time::Duration,
    /// Set while composing when an animated glyph is drawn, so animation only
    /// repaints while one is on screen.
    drew_animated: std::cell::Cell<bool>,
    epoch: Option<std::time::Instant>,
}

impl Default for IconAnimation {
    fn default() -> Self {
        Self::new(crate::config::StatusIconsConfig::default().animation_interval())
    }
}

impl IconAnimation {
    pub(crate) fn new(interval: std::time::Duration) -> Self {
        Self {
            frame: 0,
            interval,
            drew_animated: std::cell::Cell::new(false),
            epoch: None,
        }
    }

    /// The current animation frame index.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// Records that an animated glyph of this set is on screen.
    pub(crate) fn mark_drawn(&self) {
        self.drew_animated.set(true);
    }

    pub(crate) fn begin_compose(&self) {
        self.drew_animated.set(false);
    }

    /// When the next frame is due, if the last composed screen showed an animated glyph.
    pub(crate) fn next_frame_deadline(
        &self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        if !self.drew_animated.get() {
            return None;
        }
        let Some(epoch) = self.epoch else {
            return Some(now + self.interval);
        };
        let next = u32::try_from(self.frame.saturating_add(1)).unwrap_or(u32::MAX);
        epoch.checked_add(self.interval.saturating_mul(next))
    }

    /// Advance to the frame for `now`. Returns true when the visible glyphs change.
    pub(crate) fn tick(&mut self, now: std::time::Instant) -> bool {
        if !self.drew_animated.get() {
            // Nothing animated is on screen: restart the clock when one appears.
            self.epoch = None;
            return false;
        }
        let epoch = *self.epoch.get_or_insert(now);
        let interval_ms = self.interval.as_millis().max(1);
        let frame = u64::try_from(now.saturating_duration_since(epoch).as_millis() / interval_ms)
            .unwrap_or(u64::MAX);
        if frame == self.frame {
            return false;
        }
        self.frame = frame;
        true
    }
}

/// The client's agent status glyph settings: a built-in style plus per-state overrides,
/// with the current animation frame for overrides that list several glyphs.
#[derive(Debug, Clone, Default)]
pub(crate) struct StatusIndicators {
    pub(crate) style: crate::config::StatusIndicatorStyle,
    pub(crate) icons: crate::config::StatusIconsConfig,
    stagger: bool,
    animation: IconAnimation,
}

impl PartialEq for StatusIndicators {
    fn eq(&self, other: &Self) -> bool {
        self.style == other.style && self.icons == other.icons
    }
}

impl Eq for StatusIndicators {}

impl StatusIndicators {
    pub(crate) fn from_config(config: &crate::config::Config) -> Self {
        Self {
            style: config.ui.status_indicators,
            icons: config.ui.status_icons.clone(),
            stagger: config.ui.status_icons.stagger,
            animation: IconAnimation::new(config.ui.status_icons.animation_interval()),
        }
    }

    /// The configured override for `status` at the current frame, recording
    /// whether an animated glyph was drawn.
    pub(crate) fn icon(&self, status: crate::api::schema::AgentStatus) -> Option<&str> {
        let glyph = self.icons.get(status, self.animation.frame())?;
        if self.icons.is_animated(status) {
            self.animation.mark_drawn();
        }
        Some(glyph)
    }

    /// Like `icon`, but with `key`'s frame offset when `stagger` is on.
    pub(crate) fn icon_for(
        &self,
        status: crate::api::schema::AgentStatus,
        key: GlyphKey<'_>,
    ) -> Option<&str> {
        let animated = self.icons.is_animated(status);
        let glyph = self
            .icons
            .get(status, staggered_frame(&self.animation, self.stagger, key))?;
        if animated {
            self.animation.mark_drawn();
        }
        Some(glyph)
    }

    pub(crate) fn begin_compose(&self) {
        self.animation.begin_compose();
    }

    /// When the next frame is due, if the last composed screen showed an animated glyph.
    pub(crate) fn next_frame_deadline(
        &self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        self.animation.next_frame_deadline(now)
    }

    /// Advance to the frame for `now`. Returns true when the visible glyphs change.
    pub(crate) fn tick(&mut self, now: std::time::Instant) -> bool {
        self.animation.tick(now)
    }
}

/// Resolved subagent and shell row glyph sets with their own animation clocks.
#[derive(Debug, Clone, Default)]
pub(crate) struct RowStatusIcons {
    pub(crate) subagents: SubagentRowIcons,
    pub(crate) shells: ShellRowIcons,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SubagentRowIcons {
    pub(crate) icons: crate::config::SubagentStatusIconsConfig,
    stagger: bool,
    animation: IconAnimation,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ShellRowIcons {
    pub(crate) icons: crate::config::ShellStatusIconsConfig,
    stagger: bool,
    animation: IconAnimation,
}

impl SubagentRowIcons {
    /// Whether rows of this type stagger, after inheriting `[ui.status_icons]`.
    pub(crate) fn stagger(&self) -> bool {
        self.stagger
    }

    /// The configured glyph for `state` at this set's frame, recording whether
    /// an animated glyph was drawn.
    /// Unkeyed lookup; the sidebar draws through `icon_for`.
    #[cfg(test)]
    pub(crate) fn icon(&self, state: crate::api::schema::SubagentStatus) -> Option<&str> {
        let glyph = self.icons.get(state, self.animation.frame())?;
        if self.icons.is_animated(state) {
            self.animation.mark_drawn();
        }
        Some(glyph)
    }

    /// Like `icon`, but with `key`'s frame offset when `stagger` is on.
    pub(crate) fn icon_for(
        &self,
        state: crate::api::schema::SubagentStatus,
        key: GlyphKey<'_>,
    ) -> Option<&str> {
        let animated = self.icons.is_animated(state);
        let glyph = self
            .icons
            .get(state, staggered_frame(&self.animation, self.stagger, key))?;
        if animated {
            self.animation.mark_drawn();
        }
        Some(glyph)
    }
}

impl ShellRowIcons {
    /// Whether rows of this type stagger, after inheriting `[ui.status_icons]`.
    pub(crate) fn stagger(&self) -> bool {
        self.stagger
    }

    /// Unkeyed lookup; the sidebar draws through `icon_for`.
    #[cfg(test)]
    pub(crate) fn icon(&self, state: crate::api::schema::BackgroundShellStatus) -> Option<&str> {
        let glyph = self.icons.get(state, self.animation.frame())?;
        if self.icons.is_animated(state) {
            self.animation.mark_drawn();
        }
        Some(glyph)
    }

    /// Like `icon`, but with `key`'s frame offset when `stagger` is on.
    pub(crate) fn icon_for(
        &self,
        state: crate::api::schema::BackgroundShellStatus,
        key: GlyphKey<'_>,
    ) -> Option<&str> {
        let animated = self.icons.is_animated(state);
        let glyph = self
            .icons
            .get(state, staggered_frame(&self.animation, self.stagger, key))?;
        if animated {
            self.animation.mark_drawn();
        }
        Some(glyph)
    }
}

/// What a status glyph stands for, for keying its staggered frame offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlyphKind {
    Agent,
    Workspace,
    Tab,
    Subagent,
    Shell,
}

/// Identity of one drawn status glyph: kind, owning server endpoint, and id.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GlyphKey<'a> {
    kind: GlyphKind,
    endpoint: &'a str,
    id: &'a str,
    /// The row type's own stagger setting, overriding the drawing table's.
    stagger: Option<bool>,
}

impl<'a> GlyphKey<'a> {
    /// Stagger this glyph by the row type's setting, whichever table supplies
    /// the glyph (a shell row falling back to subagent glyphs keeps the shell
    /// setting).
    pub(crate) fn with_stagger(self, stagger: bool) -> Self {
        Self {
            stagger: Some(stagger),
            ..self
        }
    }

    pub(crate) fn agent(endpoint: &'a str, pane_id: &'a str) -> Self {
        Self {
            kind: GlyphKind::Agent,
            endpoint,
            id: pane_id,
            stagger: None,
        }
    }

    pub(crate) fn workspace(endpoint: &'a str, workspace_id: &'a str) -> Self {
        Self {
            kind: GlyphKind::Workspace,
            endpoint,
            id: workspace_id,
            stagger: None,
        }
    }

    pub(crate) fn tab(endpoint: &'a str, tab_id: &'a str) -> Self {
        Self {
            kind: GlyphKind::Tab,
            endpoint,
            id: tab_id,
            stagger: None,
        }
    }

    pub(crate) fn subagent(endpoint: &'a str, subagent_id: &'a str) -> Self {
        Self {
            kind: GlyphKind::Subagent,
            endpoint,
            id: subagent_id,
            stagger: None,
        }
    }

    pub(crate) fn shell(endpoint: &'a str, shell_id: &'a str) -> Self {
        Self {
            kind: GlyphKind::Shell,
            endpoint,
            id: shell_id,
            stagger: None,
        }
    }

    /// Stable frame offset: FNV-1a 64-bit over kind byte, endpoint, a 0xff
    /// separator, then id. Allocation-free and identical across runs.
    pub(crate) fn offset(&self) -> u64 {
        const BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let kind = match self.kind {
            GlyphKind::Agent => 1u8,
            GlyphKind::Workspace => 2,
            GlyphKind::Tab => 3,
            GlyphKind::Subagent => 4,
            GlyphKind::Shell => 5,
        };
        [kind]
            .iter()
            .chain(self.endpoint.as_bytes())
            .chain(&[0xff])
            .chain(self.id.as_bytes())
            .fold(BASIS, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(PRIME)
            })
    }
}

/// The clock frame, shifted by `key`'s offset when staggering an animated glyph.
fn staggered_frame(animation: &IconAnimation, stagger: bool, key: GlyphKey<'_>) -> u64 {
    if key.stagger.unwrap_or(stagger) {
        animation.frame().wrapping_add(key.offset())
    } else {
        animation.frame()
    }
}

impl RowStatusIcons {
    pub(crate) fn from_config(config: &crate::config::Config) -> Self {
        let inherited = config.ui.status_icons.animation_interval();
        let subagents = &config.ui.sidebar.subagents.status_icons;
        let shells = &config.ui.sidebar.shells.status_icons;
        Self {
            subagents: SubagentRowIcons {
                icons: subagents.clone(),
                stagger: subagents.stagger(config.ui.status_icons.stagger),
                animation: IconAnimation::new(subagents.animation_interval(inherited)),
            },
            shells: ShellRowIcons {
                icons: shells.clone(),
                stagger: shells.stagger(config.ui.status_icons.stagger),
                animation: IconAnimation::new(shells.animation_interval(inherited)),
            },
        }
    }

    pub(crate) fn begin_compose(&self) {
        self.subagents.animation.begin_compose();
        self.shells.animation.begin_compose();
    }

    /// Advance both clocks. Returns true when either changed frame.
    pub(crate) fn tick(&mut self, now: std::time::Instant) -> bool {
        let subagents = self.subagents.animation.tick(now);
        let shells = self.shells.animation.tick(now);
        subagents || shells
    }

    /// The earlier of the two clocks' next frame deadlines.
    pub(crate) fn next_frame_deadline(
        &self,
        now: std::time::Instant,
    ) -> Option<std::time::Instant> {
        self.subagents
            .animation
            .next_frame_deadline(now)
            .into_iter()
            .chain(self.shells.animation.next_frame_deadline(now))
            .min()
    }
}

/// The client's tab status indicator settings, with colors parsed once per config load.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TabStatus {
    pub(crate) enabled: bool,
    inactive_dim: u8,
    fg: Option<ratatui::style::Color>,
    colors: [Option<ratatui::style::Color>; 4],
}

impl TabStatus {
    pub(crate) fn from_config(config: &crate::config::Config) -> Self {
        use crate::api::schema::AgentStatus;
        let tab_status = &config.ui.tab_status;
        let color = |status| {
            tab_status
                .colors
                .get(status)
                .map(crate::config::parse_color)
        };
        Self {
            enabled: tab_status.enabled,
            inactive_dim: tab_status.inactive_dim.min(100),
            fg: tab_status
                .fg
                .as_deref()
                .filter(|fg| !fg.trim().is_empty())
                .map(crate::config::parse_color),
            colors: [
                color(AgentStatus::Blocked),
                color(AgentStatus::Working),
                color(AgentStatus::Done),
                color(AgentStatus::Idle),
            ],
        }
    }

    /// The tab color for `status`: the configured color, else the theme's status color.
    fn color(
        &self,
        status: crate::api::schema::AgentStatus,
        palette: &Palette,
    ) -> ratatui::style::Color {
        use crate::api::schema::AgentStatus;
        let configured = match status {
            AgentStatus::Blocked => self.colors[0],
            AgentStatus::Working => self.colors[1],
            AgentStatus::Done => self.colors[2],
            AgentStatus::Idle => self.colors[3],
            AgentStatus::Unknown => None,
        };
        configured.unwrap_or_else(|| status_color(status, palette))
    }

    /// A tab's style: the status color as background, faded toward the unfocused tab
    /// background when not focused (or dimmed by the terminal when it cannot be blended),
    /// with whichever theme text color reads better on it.
    fn tab_style(
        &self,
        status: crate::api::schema::AgentStatus,
        palette: &Palette,
        focused: bool,
    ) -> Style {
        let color = self.color(status, palette);
        let (background, modifier) = if focused || self.inactive_dim == 0 {
            (color, Modifier::empty())
        } else {
            match crate::ui::blend_color(
                color,
                palette.surface0,
                f32::from(self.inactive_dim) / 100.0,
            ) {
                Some(dimmed) => (dimmed, Modifier::empty()),
                None => (color, Modifier::DIM),
            }
        };
        Style::default()
            .bg(background)
            .fg(self.fg.unwrap_or_else(|| {
                crate::ui::readable_fg(background, panel_contrast_fg(palette), palette.text)
            }))
            .add_modifier(modifier)
    }
}

fn status_icon(status: crate::api::schema::AgentStatus, indicators: &StatusIndicators) -> &str {
    indicators
        .icon(status)
        .unwrap_or_else(|| style_status_icon(status, indicators.style))
}

/// Keyed variant of `status_icon`: staggers animated glyphs by `key` when enabled.
fn status_icon_for<'a>(
    status: crate::api::schema::AgentStatus,
    indicators: &'a StatusIndicators,
    key: GlyphKey<'_>,
) -> &'a str {
    indicators
        .icon_for(status, key)
        .unwrap_or_else(|| style_status_icon(status, indicators.style))
}

fn style_status_icon(
    status: crate::api::schema::AgentStatus,
    style: crate::config::StatusIndicatorStyle,
) -> &'static str {
    use crate::api::schema::AgentStatus;
    use crate::config::StatusIndicatorStyle;
    match (style, status) {
        (
            StatusIndicatorStyle::Dots,
            AgentStatus::Working | AgentStatus::Blocked | AgentStatus::Done,
        ) => "●",
        (StatusIndicatorStyle::Dots, AgentStatus::Idle) => "○",
        (StatusIndicatorStyle::Dots, AgentStatus::Unknown) => "·",
        (StatusIndicatorStyle::Symbols, AgentStatus::Blocked) => "×",
        (StatusIndicatorStyle::Symbols, AgentStatus::Working) => "◐",
        (StatusIndicatorStyle::Symbols, AgentStatus::Done) => "✓",
        (StatusIndicatorStyle::Symbols, AgentStatus::Idle) => "○",
        (StatusIndicatorStyle::Symbols, AgentStatus::Unknown) => "·",
    }
}

fn status_dot(status: crate::api::schema::AgentStatus) -> &'static str {
    style_status_icon(status, crate::config::StatusIndicatorStyle::Dots)
}

fn status_priority(status: crate::api::schema::AgentStatus) -> u8 {
    use crate::api::schema::AgentStatus;
    match status {
        AgentStatus::Blocked => 4,
        AgentStatus::Done => 3,
        AgentStatus::Working => 2,
        AgentStatus::Idle => 1,
        AgentStatus::Unknown => 0,
    }
}

fn status_text(status: crate::api::schema::AgentStatus) -> &'static str {
    use crate::api::schema::AgentStatus;
    match status {
        AgentStatus::Working => "working",
        AgentStatus::Blocked => "blocked",
        AgentStatus::Done => "done",
        AgentStatus::Idle => "idle",
        AgentStatus::Unknown => "unknown",
    }
}

fn status_color(
    status: crate::api::schema::AgentStatus,
    palette: &Palette,
) -> ratatui::style::Color {
    palette.agent_status_color(status)
}

fn panel_contrast_fg(palette: &Palette) -> ratatui::style::Color {
    match palette.panel_bg {
        ratatui::style::Color::Reset => palette.surface_dim,
        color => color,
    }
}

fn blit_pane_surface(target: &mut FrameData, source: &FrameData, area: Rect) {
    let copy_width = source.width.min(area.width);
    let copy_height = source.height.min(area.height);
    let hyperlink_base = target.hyperlinks.len() as u32;
    target.hyperlinks.extend(source.hyperlinks.iter().cloned());

    for row in 0..copy_height {
        for col in 0..copy_width {
            let source_index = row as usize * source.width as usize + col as usize;
            let target_x = area.x + col;
            let target_y = area.y + row;
            let target_index = target_y as usize * target.width as usize + target_x as usize;
            let (Some(source_cell), Some(target_cell)) = (
                source.cells.get(source_index),
                target.cells.get_mut(target_index),
            ) else {
                continue;
            };
            *target_cell = source_cell.clone();
            target_cell.hyperlink = source_cell.hyperlink.and_then(|index| {
                ((index as usize) < source.hyperlinks.len()).then_some(hyperlink_base + index)
            });
        }
    }

    target.cursor = source.cursor.as_ref().and_then(|cursor| {
        (cursor.x < copy_width && cursor.y < copy_height).then(|| crate::protocol::CursorState {
            x: area.x + cursor.x,
            y: area.y + cursor.y,
            visible: cursor.visible,
            shape: cursor.shape,
        })
    });
    target.graphics.clear();
}

#[cfg(test)]
mod tests;
