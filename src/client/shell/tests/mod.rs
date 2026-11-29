use super::*;
use crate::api::schema::AgentStatus;
use crate::protocol::{
    ClientShellAgent, ClientShellPane, ClientShellTab, ClientShellWorktree, PaneSurfacePane,
    PaneSurfaceSplit, PaneSurfaceSplitDirection, SurfaceRect,
};
use crossterm::event::MouseEvent;
mod space_agents;
mod text_editing;
mod token_links;

pub(super) fn snapshot() -> ClientShellSnapshot {
    ClientShellSnapshot {
        boot_id: "boot-1".into(),
        revision: 1,
        config_diagnostic: None,
        product_announcement: None,
        update_available: None,
        update_install_command: "herdr update".into(),
        server_keybindings_toml: None,
        latest_release_notes_available: false,
        integration_updates_available: false,
        worktree_directory: "/tmp/herdr-worktrees".into(),
        release_notes: None,
        focused_workspace_id: Some("ws_1".into()),
        focused_tab_id: Some("tab_1".into()),
        focused_pane_id: Some("pane_1".into()),
        tab_bar_right: Vec::new(),
        tab_bar_right_separator: " ".into(),
        agent_view_label: None,
        agent_order: Vec::new(),
        workspaces: vec![ClientShellWorkspace {
            workspace_id: "ws_1".into(),
            active_tab_id: "tab_1".into(),
            new_workspace_cwd: "/repo".into(),
            number: 1,
            label: "client-shell".into(),
            custom_label: false,
            branch: Some("main".into()),
            git_ahead_behind: None,
            tokens: Vec::new(),
            token_links: Default::default(),
            skip_index: false,
            worktree: None,
            focused: true,
            agent_status: AgentStatus::Idle,
        }],
        tabs: vec![ClientShellTab {
            tab_id: "tab_1".into(),
            workspace_id: "ws_1".into(),
            number: 1,
            label: "1".into(),
            custom_label: false,
            zoomed: false,
            focused: true,
            agent_status: AgentStatus::Idle,
        }],
        panes: vec![ClientShellPane {
            pane_id: "pane_1".into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            label: None,
            cwd: Some("/repo".into()),
            foreground_cwd: Some("/repo".into()),
            focused: true,
            right_click_passthrough: false,
        }],
        agents: Vec::new(),
        commands: Vec::new(),
        pull_requests: Vec::new(),
    }
}

fn worktree_list_result(open_workspace_id: Option<&str>) -> crate::api::schema::ResponseResult {
    crate::api::schema::ResponseResult::WorktreeList {
        source: crate::api::schema::WorktreeSourceInfo {
            repo_key: "repo-key".into(),
            repo_name: "repo".into(),
            repo_root: "/repo".into(),
            source_checkout_path: "/repo".into(),
            source_workspace_id: Some("ws_1".into()),
        },
        worktrees: vec![crate::api::schema::WorktreeInfo {
            path: "/repo-feature".into(),
            branch: Some("feature".into()),
            is_bare: false,
            is_detached: false,
            is_prunable: false,
            is_linked_worktree: true,
            open_workspace_id: open_workspace_id.map(str::to_owned),
            label: "repo".into(),
        }],
    }
}

fn surface() -> PaneSurfaceFrame {
    let surface_buffer = Buffer::with_lines(["LIVE", "PANE"]);
    PaneSurfaceFrame {
        boot_id: "boot-1".into(),
        projection_revision: 1,
        surface_revision: 1,
        frame: FrameData::from_ratatui_buffer_with_hyperlinks(
            &surface_buffer,
            Some(crate::protocol::CursorState {
                x: 1,
                y: 1,
                visible: true,
                shape: 2,
            }),
            &[],
        ),
        panes: vec![PaneSurfacePane {
            pane_id: "pane_1".into(),
            content_revision: 0,
            rect: SurfaceRect {
                x: 0,
                y: 0,
                width: 4,
                height: 2,
            },
            inner_rect: SurfaceRect {
                x: 0,
                y: 0,
                width: 4,
                height: 2,
            },
            scrollbar_rect: None,
            scroll: None,
            focused: true,
            mouse_reporting: false,
            sgr_pixel_mouse: false,
            alternate_screen_active: false,
            pixel_width: 0,
            pixel_height: 0,
        }],
        splits: Vec::new(),
        popup: None,
        graphics: crate::protocol::SurfaceGraphicsScene::default(),
    }
}

fn frame_rows(frame: &FrameData) -> Vec<String> {
    frame
        .cells
        .chunks(frame.width as usize)
        .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
        .collect()
}

/// Absolute cell position of `needle` inside `area`, for style assertions.
fn cell_symbol_position(frame: &FrameData, area: Rect, needle: &str) -> (u16, u16) {
    let rows = frame_rows(frame);
    for y in area.y..area.bottom().min(frame.height) {
        let row = &rows[y as usize];
        let slice = row
            .chars()
            .skip(area.x as usize)
            .take(area.width as usize)
            .collect::<String>();
        if let Some(byte) = slice.find(needle) {
            let column = slice[..byte].chars().count() as u16 + area.x;
            return (column, y);
        }
    }
    let visible = (area.y..area.bottom().min(frame.height))
        .map(|y| {
            rows[y as usize]
                .chars()
                .skip(area.x as usize)
                .take(area.width as usize)
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    panic!("symbol {needle:?} not found in {area:?}: {visible:?}");
}

fn pane_scroll_result(
    offset_from_bottom: u64,
    max_offset_from_bottom: u64,
    viewport_rows: u64,
) -> crate::api::schema::ResponseResult {
    crate::api::schema::ResponseResult::PaneInfo {
        pane: crate::api::schema::PaneInfo {
            pane_id: "pane_1".into(),
            terminal_id: "terminal_1".into(),
            workspace_id: "ws_1".into(),
            tab_id: "tab_1".into(),
            focused: true,
            cwd: None,
            foreground_cwd: None,
            restore_error: None,
            label: None,
            agent: None,
            title: None,
            terminal_title: None,
            terminal_title_stripped: None,
            display_agent: None,
            agent_status: crate::api::schema::AgentStatus::Unknown,
            state_labels: HashMap::new(),
            tokens: HashMap::new(),
            links: Default::default(),
            agent_session: None,
            scroll: Some(crate::api::schema::PaneScrollInfo {
                offset_from_bottom,
                max_offset_from_bottom,
                viewport_rows,
            }),
            subagents: Vec::new(),
            background_shells: Vec::new(),
            revision: 0,
        },
    }
}

fn copy_search_result(
    matches: Vec<crate::api::schema::PaneTextRange>,
    current: Option<u32>,
) -> crate::api::schema::ResponseResult {
    let total = matches.len() as u64;
    crate::api::schema::ResponseResult::PaneCopySearch {
        pane_id: "pane_1".into(),
        content_revision: 0,
        matches,
        total,
        current,
        current_global: current.map(u64::from),
    }
}

fn surface_with_popup() -> PaneSurfaceFrame {
    let mut surface = surface();
    let popup_buffer = Buffer::with_lines(["popup-live", "", ""]);
    surface.popup = Some(Box::new(crate::protocol::ClientShellPopupSurface {
        terminal_id: "terminal-popup".into(),
        title: "popup title".into(),
        width: Some(crate::protocol::ClientShellPopupSize::Cells(12)),
        height: Some(crate::protocol::ClientShellPopupSize::Cells(5)),
        frame: FrameData::from_ratatui_buffer_with_hyperlinks(
            &popup_buffer,
            Some(crate::protocol::CursorState {
                x: 2,
                y: 1,
                visible: true,
                shape: 1,
            }),
            &[],
        ),
        mouse_reporting: true,
        sgr_pixel_mouse: false,
        pixel_width: 0,
        pixel_height: 0,
    }));
    surface
}

mod agents_worktrees_notifications;
mod chrome_context;
mod close_pane;
mod close_tab;
mod copy;
mod endpoint_requests;
mod endpoints;
mod graphics;
mod input_conformance;
#[path = "input.rs"]
mod input_domain;
mod keybindings_settings;
mod link_hover;
mod mobile;
mod mouse_selection;
mod popup_focus_projection;
mod pull_requests;
mod sidebar_sections;
mod startup_overlays;

#[test]
fn status_icon_overrides_replace_style_glyphs_per_state() {
    let mut config = Config::default();
    config.ui.status_indicators = crate::config::StatusIndicatorStyle::Symbols;
    config.ui.status_icons.blocked = Some("!".into());
    config.ui.status_icons.idle = Some(String::new().into());
    let indicators = StatusIndicators::from_config(&config);

    assert_eq!(status_icon(AgentStatus::Blocked, &indicators), "!");
    assert_eq!(status_icon(AgentStatus::Working, &indicators), "◐");
    assert_eq!(status_icon(AgentStatus::Idle, &indicators), "○");
}

#[test]
fn animated_status_icons_advance_only_while_drawn() {
    let config: Config = toml::from_str(
        "[ui.status_icons]\nworking = [\"a\", \"b\", \"c\"]\nblocked = \"!\"\nanimation_interval_ms = 50\n",
    )
    .unwrap();
    let mut indicators = StatusIndicators::from_config(&config);
    let start = std::time::Instant::now();
    let interval = std::time::Duration::from_millis(50);

    // A static override never schedules animation.
    indicators.begin_compose();
    assert_eq!(status_icon(AgentStatus::Blocked, &indicators), "!");
    assert_eq!(indicators.next_frame_deadline(start), None);
    assert!(!indicators.tick(start + interval));

    // Drawing an animated glyph starts the clock on the next tick.
    indicators.begin_compose();
    assert_eq!(status_icon(AgentStatus::Working, &indicators), "a");
    assert_eq!(
        indicators.next_frame_deadline(start),
        Some(start + interval)
    );
    assert!(!indicators.tick(start));
    assert_eq!(
        indicators.next_frame_deadline(start),
        Some(start + interval)
    );
    assert!(indicators.tick(start + interval));
    assert_eq!(status_icon(AgentStatus::Working, &indicators), "b");
    assert!(!indicators.tick(start + interval + interval / 2));
    assert!(indicators.tick(start + interval * 2));
    assert_eq!(status_icon(AgentStatus::Working, &indicators), "c");
    assert!(indicators.tick(start + interval * 3));
    assert_eq!(status_icon(AgentStatus::Working, &indicators), "a");

    // Once no animated glyph is drawn, ticks stop requesting repaints.
    indicators.begin_compose();
    assert_eq!(indicators.next_frame_deadline(start), None);
    assert!(!indicators.tick(start + interval * 10));
}

#[test]
fn glyph_key_offset_is_stable_and_namespaced() {
    // Frozen value: changing the hash would reshuffle every user's steps.
    assert_eq!(GlyphKey::agent("local", "p_1").offset(), 0x833448d13f5560dc);
    assert_eq!(
        GlyphKey::agent("local", "p_1").offset(),
        GlyphKey::agent("local", "p_1").offset()
    );
    let kinds = [
        GlyphKey::agent("e", "1").offset(),
        GlyphKey::workspace("e", "1").offset(),
        GlyphKey::tab("e", "1").offset(),
        GlyphKey::subagent("e", "1").offset(),
        GlyphKey::shell("e", "1").offset(),
    ];
    for (i, a) in kinds.iter().enumerate() {
        for b in &kinds[i + 1..] {
            assert_ne!(a, b);
        }
    }
    assert_ne!(
        GlyphKey::agent("a", "1").offset(),
        GlyphKey::agent("b", "1").offset()
    );
    // The separator keeps endpoint/id boundaries distinct.
    assert_ne!(
        GlyphKey::agent("ab", "c").offset(),
        GlyphKey::agent("a", "bc").offset()
    );
}

#[test]
fn keyed_status_icons_stagger_only_when_enabled_and_animated() {
    let key = GlyphKey::agent("local", "p_1");
    let offset = key.offset();
    let other = GlyphKey::agent("local", "p_2");
    let toml = |stagger: bool| {
        toml::from_str::<Config>(&format!(
            "[ui.status_icons]\nworking = [\"a\", \"b\", \"c\"]\nblocked = \"!\"\nstagger = {stagger}\n\
             [ui.sidebar.subagents.status_icons]\nrunning = [\"a\", \"b\", \"c\", \"d\"]\ndone = \"x\"\n\
             [ui.sidebar.shells.status_icons]\nrunning = [\"a\", \"b\", \"c\", \"d\"]\n"
        ))
        .unwrap()
    };

    // Off: keyed lookups match the unkeyed ones at every frame.
    let mut off = (
        StatusIndicators::from_config(&toml(false)),
        RowStatusIcons::from_config(&toml(false)),
    );
    // On: frame index is (frame + offset) % len.
    let mut on = (
        StatusIndicators::from_config(&toml(true)),
        RowStatusIcons::from_config(&toml(true)),
    );
    let start = std::time::Instant::now();
    let interval = std::time::Duration::from_millis(120);
    for step in 0..8u32 {
        let now = start + interval * step;
        for set in [&mut off, &mut on] {
            set.0.begin_compose();
            set.1.begin_compose();
            let _ = status_icon(AgentStatus::Working, &set.0);
            let _ = set
                .1
                .subagents
                .icon(crate::api::schema::SubagentStatus::Running);
            let _ = set
                .1
                .shells
                .icon(crate::api::schema::BackgroundShellStatus::Running);
            set.0.tick(now);
            set.1.tick(now);
        }
        let frame = u64::from(step);
        let expect = |len: u64, off: u64| usize::try_from((frame + off) % len).unwrap();
        let three = ["a", "b", "c"];
        let four = ["a", "b", "c", "d"];

        for k in [key, other] {
            assert_eq!(
                status_icon_for(AgentStatus::Working, &off.0, k),
                status_icon(AgentStatus::Working, &off.0)
            );
            assert_eq!(
                off.1
                    .subagents
                    .icon_for(crate::api::schema::SubagentStatus::Running, k),
                off.1
                    .subagents
                    .icon(crate::api::schema::SubagentStatus::Running)
            );
            assert_eq!(
                off.1
                    .shells
                    .icon_for(crate::api::schema::BackgroundShellStatus::Running, k),
                off.1
                    .shells
                    .icon(crate::api::schema::BackgroundShellStatus::Running)
            );
        }
        assert_eq!(
            status_icon_for(AgentStatus::Working, &on.0, key),
            three[expect(3, offset)]
        );
        assert_eq!(
            on.1.subagents
                .icon_for(crate::api::schema::SubagentStatus::Running, key),
            Some(four[expect(4, offset)])
        );
        assert_eq!(
            on.1.shells
                .icon_for(crate::api::schema::BackgroundShellStatus::Running, key),
            Some(four[expect(4, offset)])
        );
        // Static glyphs are never shifted.
        assert_eq!(status_icon_for(AgentStatus::Blocked, &on.0, key), "!");
        assert_eq!(
            on.1.subagents
                .icon_for(crate::api::schema::SubagentStatus::Done, key),
            Some("x")
        );
    }

    // Keyed drawing of an animated glyph still schedules animation; static does not.
    on.0.begin_compose();
    assert_eq!(status_icon_for(AgentStatus::Blocked, &on.0, key), "!");
    assert_eq!(on.0.next_frame_deadline(start), None);
    let _ = status_icon_for(AgentStatus::Working, &on.0, key);
    assert!(on.0.next_frame_deadline(start).is_some());
}

#[test]
fn row_status_icon_clocks_inherit_or_override_the_agent_interval() {
    let config: Config = toml::from_str(
        "[ui.status_icons]\nanimation_interval_ms = 80\n\
         [ui.sidebar.subagents.status_icons]\nrunning = [\"a\", \"b\"]\n\
         [ui.sidebar.shells.status_icons]\nrunning = [\"c\", \"d\"]\nanimation_interval_ms = 200\n",
    )
    .unwrap();
    let mut icons = RowStatusIcons::from_config(&config);
    let start = std::time::Instant::now();

    // Nothing animated drawn yet: no deadline, no repaint.
    icons.begin_compose();
    assert_eq!(icons.next_frame_deadline(start), None);
    assert!(!icons.tick(start));

    // Subagents inherit 80 ms.
    assert_eq!(
        icons
            .subagents
            .icon(crate::api::schema::SubagentStatus::Running),
        Some("a")
    );
    assert_eq!(
        icons.next_frame_deadline(start),
        Some(start + std::time::Duration::from_millis(80))
    );
    assert!(!icons.tick(start));
    assert!(icons.tick(start + std::time::Duration::from_millis(80)));
    assert_eq!(
        icons
            .subagents
            .icon(crate::api::schema::SubagentStatus::Running),
        Some("b")
    );

    // Shells use their own 200 ms; the earliest deadline wins.
    icons.begin_compose();
    assert_eq!(
        icons
            .shells
            .icon(crate::api::schema::BackgroundShellStatus::Running),
        Some("c")
    );
    assert_eq!(
        icons.next_frame_deadline(start),
        Some(start + std::time::Duration::from_millis(200))
    );
    assert_eq!(
        icons
            .subagents
            .icon(crate::api::schema::SubagentStatus::Running),
        Some("b")
    );
    assert_eq!(
        icons.next_frame_deadline(start),
        Some(start + std::time::Duration::from_millis(160))
    );

    // The interval floor applies to an inherited value too.
    let config: Config = toml::from_str("[ui.status_icons]\nanimation_interval_ms = 1\n").unwrap();
    let icons = RowStatusIcons::from_config(&config);
    assert_eq!(
        icons
            .subagents
            .icons
            .animation_interval(std::time::Duration::from_millis(1)),
        std::time::Duration::from_millis(16)
    );
}
