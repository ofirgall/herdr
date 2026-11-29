mod rules;

pub use rules::SidebarTokenRule;

use std::collections::BTreeMap;
use std::time::Duration;

use crossterm::event::KeyModifiers;
use serde::{Deserialize, Serialize};

use super::model::{StatusIconFrames, MIN_STATUS_ICON_ANIMATION_INTERVAL_MS};
use crate::api::schema::{BackgroundShellStatus, SubagentStatus};
use crate::detect::Agent;

const MAX_SIDEBAR_ROWS: usize = 16;
const MAX_SIDEBAR_TOKENS_PER_ROW: usize = 16;
const DEFAULT_SIDEBAR_ROW_GAP: u16 = 0;

fn deserialize_sidebar_rows<'de, D, T>(deserializer: D) -> Result<Vec<Vec<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + SidebarRowToken,
{
    let rows = Vec::<Vec<T>>::deserialize(deserializer)?;
    validate_sidebar_rows(&rows).map_err(serde::de::Error::custom)?;
    Ok(rows)
}

/// A token that may appear in a sidebar row.
trait SidebarRowToken {
    /// Whether this is the `spacer` alignment marker, which does not count
    /// toward the per-row token limit.
    fn is_spacer(&self) -> bool;
}

impl SidebarRowToken for AgentSidebarToken {
    fn is_spacer(&self) -> bool {
        matches!(self.parts().0, Self::Spacer)
    }
}

impl SidebarRowToken for SpaceSidebarToken {
    fn is_spacer(&self) -> bool {
        matches!(self.parts().0, Self::Spacer)
    }
}

fn validate_sidebar_rows<T: SidebarRowToken>(rows: &[Vec<T>]) -> Result<(), String> {
    if rows.len() > MAX_SIDEBAR_ROWS {
        return Err(format!(
            "sidebar layouts may contain at most {MAX_SIDEBAR_ROWS} rows"
        ));
    }
    if rows.iter().any(|row| {
        row.iter().filter(|token| !token.is_spacer()).count() > MAX_SIDEBAR_TOKENS_PER_ROW
    }) {
        return Err(format!(
            "sidebar rows may contain at most {MAX_SIDEBAR_TOKENS_PER_ROW} tokens"
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarTokenColor {
    r: u8,
    g: u8,
    b: u8,
}

impl SidebarTokenColor {
    pub(crate) fn ratatui(self) -> ratatui::style::Color {
        ratatui::style::Color::Rgb(self.r, self.g, self.b)
    }
}

impl Serialize for SidebarTokenColor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b))
    }
}

impl<'de> Deserialize<'de> for SidebarTokenColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        let hex = value.strip_prefix('#').filter(|hex| {
            hex.is_ascii()
                && matches!(hex.len(), 3 | 6)
                && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
        let Some(hex) = hex else {
            return Err(serde::de::Error::custom(
                "sidebar token fg must be #RGB or #RRGGBB",
            ));
        };
        let (r, g, b) = if hex.len() == 3 {
            let mut digits = hex
                .bytes()
                .map(|byte| char::from(byte).to_digit(16).expect("validated hex digit") as u8 * 17);
            (
                digits.next().expect("three hex digits"),
                digits.next().expect("three hex digits"),
                digits.next().expect("three hex digits"),
            )
        } else {
            (
                u8::from_str_radix(&hex[0..2], 16).expect("validated hex digits"),
                u8::from_str_radix(&hex[2..4], 16).expect("validated hex digits"),
                u8::from_str_radix(&hex[4..6], 16).expect("validated hex digits"),
            )
        };
        Ok(Self { r, g, b })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SidebarTokenStyle {
    pub fg: Option<SidebarTokenColor>,
    pub bold: Option<bool>,
    pub dim: Option<bool>,
}

impl SidebarTokenStyle {
    /// This style with every field `over` sets replaced by `over`'s value.
    pub(crate) fn overlaid(self, over: Self) -> Self {
        Self {
            fg: over.fg.or(self.fg),
            bold: over.bold.or(self.bold),
            dim: over.dim.or(self.dim),
        }
    }
}

struct SerializedTokenStyle(SidebarTokenStyle);

impl Serialize for SerializedTokenStyle {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        if let Some(fg) = self.0.fg {
            map.serialize_entry("fg", &fg)?;
        }
        if let Some(bold) = self.0.bold {
            map.serialize_entry("bold", &bold)?;
        }
        if let Some(dim) = self.0.dim {
            map.serialize_entry("dim", &dim)?;
        }
        map.end()
    }
}

/// A validated `{}` template (the `index` token's `format`, the
/// `tab_stripped` token's `prefix`), split around the placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceholderTemplate {
    pub before: String,
    pub after: String,
}

const MAX_INDEX_FORMAT_CHARS: usize = 16;
const MAX_TAB_PREFIX_CHARS: usize = 32;

impl PlaceholderTemplate {
    /// `subject` names the option in error messages, for example
    /// "the `index` format".
    fn parse(value: &str, subject: &str, max_chars: usize) -> Result<Self, String> {
        if value.chars().count() > max_chars {
            return Err(format!(
                "{subject} may contain at most {max_chars} characters"
            ));
        }
        if value.chars().any(char::is_control) {
            return Err(format!("{subject} must not contain control characters"));
        }
        let placeholder_error = || format!("{subject} must contain exactly one `{{}}`");
        let Some((before, after)) = value.split_once("{}") else {
            return Err(placeholder_error());
        };
        if before.contains(['{', '}']) || after.contains(['{', '}']) {
            return Err(placeholder_error());
        }
        Ok(Self {
            before: before.to_string(),
            after: after.to_string(),
        })
    }

    fn template(&self) -> String {
        format!("{}{{}}{}", self.before, self.after)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentSidebarToken {
    StateIcon,
    StateText,
    Machine,
    Workspace,
    Tab,
    Pane,
    Agent,
    AgentIndex,
    /// `agent_index` on the focused agent's row only.
    AgentIndexFocused,
    TerminalTitle,
    TerminalTitleStripped,
    /// The tab name without its leading jump-number prefix.
    TabStripped,
    /// Pushes the tokens after it to the right edge of the row.
    Spacer,
    Custom(String),
    Styled {
        token: Box<AgentSidebarToken>,
        style: SidebarTokenStyle,
        rules: Vec<SidebarTokenRule>,
        /// Exact prefix template for `tab_stripped`.
        prefix: Option<PlaceholderTemplate>,
        /// Style applied over `style` and rules on the focused agent's row.
        focused: Option<SidebarTokenStyle>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceSidebarToken {
    Index,
    StateIcon,
    StateText,
    Workspace,
    Branch,
    GitStatus,
    /// Pushes the tokens after it to the right edge of the row.
    Spacer,
    Custom(String),
    Styled {
        token: Box<SpaceSidebarToken>,
        style: SidebarTokenStyle,
        rules: Vec<SidebarTokenRule>,
        format: Option<PlaceholderTemplate>,
        /// Style applied over `style` and rules on the focused space.
        focused: Option<SidebarTokenStyle>,
    },
}

impl AgentSidebarToken {
    pub(crate) fn focused_style(&self) -> Option<SidebarTokenStyle> {
        match self {
            Self::Styled { focused, .. } => *focused,
            _ => None,
        }
    }

    pub(crate) fn tab_prefix(&self) -> Option<&PlaceholderTemplate> {
        match self {
            Self::Styled { prefix, .. } => prefix.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn style_for_value(&self, value: &str) -> Option<SidebarTokenStyle> {
        match self {
            Self::Styled { style, rules, .. } => rules::matching_style(rules, *style, value),
            _ => Some(SidebarTokenStyle::default()),
        }
    }

    pub(crate) fn parts(&self) -> (&Self, SidebarTokenStyle) {
        match self {
            Self::Styled { token, style, .. } => (token, *style),
            token => (token, SidebarTokenStyle::default()),
        }
    }
}

impl SpaceSidebarToken {
    pub(crate) fn focused_style(&self) -> Option<SidebarTokenStyle> {
        match self {
            Self::Styled { focused, .. } => *focused,
            _ => None,
        }
    }

    pub(crate) fn index_format(&self) -> Option<&PlaceholderTemplate> {
        match self {
            Self::Styled { format, .. } => format.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn style_for_value(&self, value: &str) -> Option<SidebarTokenStyle> {
        match self {
            Self::Styled { style, rules, .. } => rules::matching_style(rules, *style, value),
            _ => Some(SidebarTokenStyle::default()),
        }
    }

    pub(crate) fn parts(&self) -> (&Self, SidebarTokenStyle) {
        match self {
            Self::Styled { token, style, .. } => (token, *style),
            token => (token, SidebarTokenStyle::default()),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStyledSidebarToken {
    token: String,
    #[serde(default)]
    fg: Option<SidebarTokenColor>,
    #[serde(default)]
    bold: Option<bool>,
    #[serde(default)]
    dim: Option<bool>,
    #[serde(default)]
    rules: Vec<SidebarTokenRule>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    prefix: Option<String>,
    #[serde(default)]
    focused: Option<RawFocusedStyle>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFocusedStyle {
    #[serde(default)]
    fg: Option<SidebarTokenColor>,
    #[serde(default)]
    bold: Option<bool>,
    #[serde(default)]
    dim: Option<bool>,
}

type ParsedSidebarToken = (
    String,
    Option<SidebarTokenStyle>,
    Vec<SidebarTokenRule>,
    Option<PlaceholderTemplate>,
    Option<PlaceholderTemplate>,
    Option<SidebarTokenStyle>,
);

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSidebarToken {
    Plain(String),
    Styled(RawStyledSidebarToken),
}

impl RawSidebarToken {
    fn parts(self) -> Result<ParsedSidebarToken, String> {
        match self {
            Self::Plain(token) => Ok((token, None, Vec::new(), None, None, None)),
            Self::Styled(token) => {
                if token.rules.len() > 16 {
                    return Err("sidebar tokens may contain at most 16 rules".into());
                }
                if !token.rules.is_empty()
                    && matches!(token.token.as_str(), "state_icon" | "git_status" | "spacer")
                {
                    return Err("sidebar rules require a text-valued token".into());
                }
                let format = match token.format.as_deref() {
                    None => None,
                    Some(_) if token.token != "index" => {
                        return Err("`format` is only supported on the `index` token".into());
                    }
                    Some(value) => Some(PlaceholderTemplate::parse(
                        value,
                        "the `index` format",
                        MAX_INDEX_FORMAT_CHARS,
                    )?),
                };
                let prefix = match token.prefix.as_deref() {
                    None => None,
                    Some(_) if token.token != "tab_stripped" => {
                        return Err("`prefix` is only supported on the `tab_stripped` token".into());
                    }
                    Some(value) => Some(PlaceholderTemplate::parse(
                        value,
                        "the `tab_stripped` prefix",
                        MAX_TAB_PREFIX_CHARS,
                    )?),
                };
                Ok((
                    token.token,
                    Some(SidebarTokenStyle {
                        fg: token.fg,
                        bold: token.bold,
                        dim: token.dim,
                    }),
                    token.rules,
                    format,
                    prefix,
                    token.focused.map(|focused| SidebarTokenStyle {
                        fg: focused.fg,
                        bold: focused.bold,
                        dim: focused.dim,
                    }),
                ))
            }
        }
    }
}

fn parse_sidebar_token<T>(value: String, builtins: &[(&str, T)]) -> Result<T, String>
where
    T: Clone + From<String>,
{
    if let Some((_, token)) = builtins.iter().find(|(name, _)| *name == value) {
        return Ok(token.clone());
    }
    let Some(name) = value.strip_prefix('$') else {
        return Err(format!(
            "unknown sidebar token `{value}`; custom tokens must start with `$`"
        ));
    };
    if name.is_empty()
        || name.len() > 32
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
    {
        return Err(format!("invalid custom sidebar token `{value}`"));
    }
    Ok(T::from(name.to_string()))
}

fn serialize_styled_token<S>(
    name: String,
    style: SidebarTokenStyle,
    rules: &[SidebarTokenRule],
    format: Option<&PlaceholderTemplate>,
    prefix: Option<&PlaceholderTemplate>,
    focused: Option<SidebarTokenStyle>,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    use serde::ser::SerializeMap;
    let mut map = serializer.serialize_map(None)?;
    map.serialize_entry("token", &name)?;
    if let Some(fg) = style.fg {
        map.serialize_entry("fg", &fg)?;
    }
    if let Some(bold) = style.bold {
        map.serialize_entry("bold", &bold)?;
    }
    if let Some(dim) = style.dim {
        map.serialize_entry("dim", &dim)?;
    }
    if !rules.is_empty() {
        map.serialize_entry("rules", rules)?;
    }
    if let Some(format) = format {
        map.serialize_entry("format", &format.template())?;
    }
    if let Some(prefix) = prefix {
        map.serialize_entry("prefix", &prefix.template())?;
    }
    if let Some(focused) = focused {
        map.serialize_entry("focused", &SerializedTokenStyle(focused))?;
    }
    map.end()
}

fn agent_token_name(token: &AgentSidebarToken) -> String {
    match token {
        AgentSidebarToken::StateIcon => "state_icon".into(),
        AgentSidebarToken::StateText => "state_text".into(),
        AgentSidebarToken::Machine => "machine".into(),
        AgentSidebarToken::Workspace => "workspace".into(),
        AgentSidebarToken::Tab => "tab".into(),
        AgentSidebarToken::Pane => "pane".into(),
        AgentSidebarToken::Agent => "agent".into(),
        AgentSidebarToken::AgentIndex => "agent_index".into(),
        AgentSidebarToken::AgentIndexFocused => "agent_index_focused".into(),
        AgentSidebarToken::TerminalTitle => "terminal_title".into(),
        AgentSidebarToken::TerminalTitleStripped => "terminal_title_stripped".into(),
        AgentSidebarToken::TabStripped => "tab_stripped".into(),
        AgentSidebarToken::Spacer => "spacer".into(),
        AgentSidebarToken::Custom(name) => format!("${name}"),
        AgentSidebarToken::Styled { token, .. } => agent_token_name(token),
    }
}

fn space_token_name(token: &SpaceSidebarToken) -> String {
    match token {
        SpaceSidebarToken::Index => "index".into(),
        SpaceSidebarToken::StateIcon => "state_icon".into(),
        SpaceSidebarToken::StateText => "state_text".into(),
        SpaceSidebarToken::Workspace => "workspace".into(),
        SpaceSidebarToken::Branch => "branch".into(),
        SpaceSidebarToken::GitStatus => "git_status".into(),
        SpaceSidebarToken::Spacer => "spacer".into(),
        SpaceSidebarToken::Custom(name) => format!("${name}"),
        SpaceSidebarToken::Styled { token, .. } => space_token_name(token),
    }
}

impl Serialize for AgentSidebarToken {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Styled {
                token,
                style,
                rules,
                prefix,
                focused,
            } => serialize_styled_token(
                agent_token_name(token),
                *style,
                rules,
                None,
                prefix.as_ref(),
                *focused,
                serializer,
            ),
            token => serializer.serialize_str(&agent_token_name(token)),
        }
    }
}

impl From<String> for AgentSidebarToken {
    fn from(value: String) -> Self {
        Self::Custom(value)
    }
}

impl<'de> Deserialize<'de> for AgentSidebarToken {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let (value, style, rules, _, prefix, focused) = RawSidebarToken::deserialize(deserializer)?
            .parts()
            .map_err(serde::de::Error::custom)?;
        let token = parse_sidebar_token(
            value,
            &[
                ("state_icon", Self::StateIcon),
                ("state_text", Self::StateText),
                ("machine", Self::Machine),
                ("workspace", Self::Workspace),
                ("tab", Self::Tab),
                ("pane", Self::Pane),
                ("agent", Self::Agent),
                ("agent_index", Self::AgentIndex),
                ("agent_index_focused", Self::AgentIndexFocused),
                ("terminal_title", Self::TerminalTitle),
                ("terminal_title_stripped", Self::TerminalTitleStripped),
                ("tab_stripped", Self::TabStripped),
                ("spacer", Self::Spacer),
            ],
        )
        .map_err(serde::de::Error::custom)?;
        Ok(style.map_or(token.clone(), |style| Self::Styled {
            token: Box::new(token),
            style,
            rules,
            prefix,
            focused,
        }))
    }
}

impl Serialize for SpaceSidebarToken {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            Self::Styled {
                token,
                style,
                rules,
                format,
                focused,
            } => serialize_styled_token(
                space_token_name(token),
                *style,
                rules,
                format.as_ref(),
                None,
                *focused,
                serializer,
            ),
            token => serializer.serialize_str(&space_token_name(token)),
        }
    }
}

impl From<String> for SpaceSidebarToken {
    fn from(value: String) -> Self {
        Self::Custom(value)
    }
}

impl<'de> Deserialize<'de> for SpaceSidebarToken {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let (value, style, rules, format, _, focused) = RawSidebarToken::deserialize(deserializer)?
            .parts()
            .map_err(serde::de::Error::custom)?;
        let token = parse_sidebar_token(
            value,
            &[
                ("index", Self::Index),
                ("state_icon", Self::StateIcon),
                ("state_text", Self::StateText),
                ("workspace", Self::Workspace),
                ("branch", Self::Branch),
                ("git_status", Self::GitStatus),
                ("spacer", Self::Spacer),
            ],
        )
        .map_err(serde::de::Error::custom)?;
        Ok(style.map_or(token.clone(), |style| Self::Styled {
            token: Box::new(token),
            style,
            rules,
            format,
            focused,
        }))
    }
}

type AgentSidebarRows = Vec<Vec<AgentSidebarToken>>;
type SpaceSidebarRows = Vec<Vec<SpaceSidebarToken>>;

fn deserialize_rows_by_agent<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, AgentSidebarRows>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let rows_by_agent = BTreeMap::<String, AgentSidebarRows>::deserialize(deserializer)?;
    for (id, rows) in &rows_by_agent {
        if crate::detect::parse_canonical_agent_label(id).is_none() {
            return Err(serde::de::Error::custom(format!(
                "unknown canonical agent id `{id}` in sidebar rows_by_agent"
            )));
        }
        validate_sidebar_rows(rows).map_err(serde::de::Error::custom)?;
    }
    Ok(rows_by_agent)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct AgentsSidebarConfig {
    /// Whether the agents section is shown in the sidebar.
    pub enabled: bool,
    #[serde(deserialize_with = "deserialize_sidebar_rows")]
    pub rows: AgentSidebarRows,
    #[serde(default, deserialize_with = "deserialize_rows_by_agent")]
    pub rows_by_agent: BTreeMap<String, AgentSidebarRows>,
    pub row_gap: u16,
}

impl AgentsSidebarConfig {
    pub(crate) fn rows_for_agent(&self, agent: Option<Agent>) -> &AgentSidebarRows {
        agent
            .and_then(|agent| self.rows_by_agent.get(crate::detect::agent_label(agent)))
            .unwrap_or(&self.rows)
    }
}

impl Default for AgentsSidebarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rows: vec![
                vec![
                    AgentSidebarToken::StateIcon,
                    AgentSidebarToken::Machine,
                    AgentSidebarToken::Workspace,
                    AgentSidebarToken::Tab,
                ],
                vec![AgentSidebarToken::Agent],
            ],
            rows_by_agent: BTreeMap::new(),
            row_gap: DEFAULT_SIDEBAR_ROW_GAP,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SpacesSidebarConfig {
    /// Whether the spaces section is shown in the sidebar.
    pub enabled: bool,
    #[serde(deserialize_with = "deserialize_sidebar_rows")]
    pub rows: SpaceSidebarRows,
    /// Blank rows before a top-level space (between worktree groups and
    /// unrelated spaces).
    pub row_gap: u16,
    /// Blank rows before each indented worktree child, so a group's spaces are
    /// spaced too. The tree connector continues through these rows.
    pub subspace_row_gap: u16,
    /// Apply `row_gap` and `subspace_row_gap` only after a space whose agent
    /// children are shown, so spaces without visible agents stay packed.
    pub row_gap_after_agents_only: bool,
    /// Whether space rows render their aggregate agent status (`state_icon`
    /// and `state_text`). Agent children keep their own status either way.
    pub show_status: bool,
    /// Default visibility of each space's agents as child entries.
    pub agents: SpaceAgentsMode,
    /// Row layout of an agent child entry; reuses the agent token vocabulary.
    #[serde(deserialize_with = "deserialize_sidebar_rows")]
    pub agent_rows: AgentSidebarRows,
}

/// Whether spaces show their agents as indented children by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceAgentsMode {
    /// No children and no per-space toggle.
    #[default]
    Off,
    /// Children are hidden until a space is expanded.
    Collapsed,
    /// Children are shown until a space is collapsed.
    Expanded,
}

impl SpaceAgentsMode {
    /// Effective visibility of one space's children given a user override.
    pub(crate) fn expanded(self, override_expanded: Option<bool>) -> bool {
        match self {
            Self::Off => false,
            Self::Collapsed => override_expanded.unwrap_or(false),
            Self::Expanded => override_expanded.unwrap_or(true),
        }
    }
}

impl Default for SpacesSidebarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rows: vec![
                vec![SpaceSidebarToken::StateIcon, SpaceSidebarToken::Workspace],
                vec![SpaceSidebarToken::Branch, SpaceSidebarToken::GitStatus],
            ],
            row_gap: DEFAULT_SIDEBAR_ROW_GAP,
            subspace_row_gap: 0,
            row_gap_after_agents_only: false,
            show_status: true,
            agents: SpaceAgentsMode::Off,
            agent_rows: vec![vec![AgentSidebarToken::StateIcon, AgentSidebarToken::Tab]],
        }
    }
}

/// Which click opens the link of a sidebar token.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TokenLinkClick {
    /// A plain click (no ctrl/alt/super/meta/hyper) opens the link.
    #[default]
    Click,
    /// A click holding exactly these modifiers opens the link.
    Modifier(KeyModifiers),
    /// Links are neither underlined nor clickable.
    Off,
}

impl TokenLinkClick {
    fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        if trimmed.eq_ignore_ascii_case("click") {
            return Some(Self::Click);
        }
        if trimmed.eq_ignore_ascii_case("off") {
            return Some(Self::Off);
        }
        super::model::parse_modifier_combination(trimmed).map(Self::Modifier)
    }

    fn as_config_string(self) -> String {
        match self {
            Self::Click => "click".to_owned(),
            Self::Off => "off".to_owned(),
            Self::Modifier(modifiers) => [
                (KeyModifiers::CONTROL, "ctrl"),
                (KeyModifiers::ALT, "alt"),
                (KeyModifiers::SUPER, "cmd"),
                (KeyModifiers::META, "meta"),
                (KeyModifiers::HYPER, "hyper"),
            ]
            .into_iter()
            .filter(|(modifier, _)| modifiers.contains(*modifier))
            .map(|(_, name)| name)
            .collect::<Vec<_>>()
            .join("+"),
        }
    }

    /// Whether a left click carrying `modifiers` opens a token link.
    /// Shift is ignored: terminals commonly reserve shift-click for their own
    /// selection, so it neither enables nor blocks the click.
    pub fn matches(self, modifiers: KeyModifiers) -> bool {
        let modifiers = modifiers - KeyModifiers::SHIFT;
        match self {
            Self::Click => modifiers.is_empty(),
            Self::Modifier(required) => modifiers == required,
            Self::Off => false,
        }
    }

    pub fn is_off(self) -> bool {
        self == Self::Off
    }
}

/// Serde form of [`TokenLinkClick`]: a string, so the config reference lists
/// it as a string rather than an enum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenLinkClickConfig(TokenLinkClick);

impl TokenLinkClickConfig {
    pub fn mode(self) -> TokenLinkClick {
        self.0
    }
}

impl<'de> Deserialize<'de> for TokenLinkClickConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        TokenLinkClick::parse(&value).map(Self).ok_or_else(|| {
            serde::de::Error::custom(
                "token_link_click must be click, off, ctrl/control, alt/option, cmd/command/super, meta, hyper, or a + separated combination without shift",
            )
        })
    }
}

impl Serialize for TokenLinkClickConfig {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0.as_config_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SidebarConfig {
    pub agents: AgentsSidebarConfig,
    pub spaces: SpacesSidebarConfig,
    /// The pull requests section, listing the `[pull_requests]` repositories.
    pub pull_requests: PullRequestsSidebarConfig,
    /// Which click opens the link of a metadata token that carries one.
    pub token_link_click: TokenLinkClickConfig,
    /// Whether a metadata token that carries a link is drawn underlined.
    pub token_link_underline: bool,
    /// Glyphs of the sidebar's tree connectors.
    pub tree: SidebarTreeConfig,
    /// Glyphs of the subagent controls on agent children in the spaces sidebar.
    pub subagents: SubagentGlyphsConfig,
    /// Prefix and status glyphs of the background shell rows in the spaces sidebar.
    pub shells: ShellGlyphsConfig,
}

impl Default for SidebarConfig {
    fn default() -> Self {
        Self {
            agents: AgentsSidebarConfig::default(),
            spaces: SpacesSidebarConfig::default(),
            pull_requests: PullRequestsSidebarConfig::default(),
            token_link_click: TokenLinkClickConfig::default(),
            token_link_underline: true,
            tree: SidebarTreeConfig::default(),
            subagents: SubagentGlyphsConfig::default(),
            shells: ShellGlyphsConfig::default(),
        }
    }
}

/// Glyphs of the sidebar's tree connectors.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SidebarTreeConfig {
    /// Connectors of worktree spaces under their parent space.
    pub worktrees: TreeGlyphsConfig,
    /// Connectors of agents listed under their space.
    pub agents: TreeGlyphsConfig,
}

/// One tree's connector glyphs. `branch` and `last` fill two columns and
/// `rail` one; shorter values are padded with spaces and longer ones cut.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct TreeGlyphsConfig {
    /// Connector of a child with more siblings below it. Default: "├─".
    pub branch: String,
    /// Connector of the last child. Default: "└─".
    pub last: String,
    /// Line continuing past rows that are not connectors. Default: "│".
    pub rail: String,
}

impl Default for TreeGlyphsConfig {
    fn default() -> Self {
        Self {
            branch: "├─".into(),
            last: "└─".into(),
            rail: "│".into(),
        }
    }
}

/// Glyphs of the subagent controls at the right edge of an agent child's
/// first row. Each fills one column; shorter values are padded with a space
/// and longer ones cut.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SubagentGlyphsConfig {
    /// Icon that switches the subagent and shell rows between the current
    /// list and the session history. Default: "↺".
    pub history_icon: String,
    /// Chevron of an agent whose subagent rows are shown. Default: "▾".
    pub expanded_icon: String,
    /// Chevron of an agent whose subagent rows are collapsed. Default: "▸".
    pub collapsed_icon: String,
    /// Text drawn before each subagent row's description. Default: "" (none).
    pub prefix: String,
    /// Per-state status glyphs of subagent rows.
    pub status_icons: SubagentStatusIconsConfig,
}

impl Default for SubagentGlyphsConfig {
    fn default() -> Self {
        Self {
            history_icon: "↺".into(),
            expanded_icon: "▾".into(),
            collapsed_icon: "▸".into(),
            prefix: String::new(),
            status_icons: SubagentStatusIconsConfig::default(),
        }
    }
}

/// Resolved delay between animation frames: `own` when set, else `inherited`,
/// raised to the shared minimum.
fn resolve_animation_interval(own: Option<u64>, inherited: Duration) -> Duration {
    own.map_or(inherited, Duration::from_millis)
        .max(Duration::from_millis(MIN_STATUS_ICON_ANIMATION_INTERVAL_MS))
}

/// Per-state glyphs of subagent rows. Each state takes one glyph or an array
/// of frames; unset or empty states keep the default glyph.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct SubagentStatusIconsConfig {
    /// Glyph or animation frames for running subagents. Default: unset (the agent working glyph).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<StatusIconFrames>,
    /// Glyph or animation frames for finished subagents. Default: unset (the agent done glyph).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<StatusIconFrames>,
    /// Glyph or animation frames for subagents interrupted by a resumed session. Default: unset ("!").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<StatusIconFrames>,
    /// Delay between animation frames in milliseconds; values below 16 are raised to 16. Default: unset (ui.status_icons.animation_interval_ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_interval_ms: Option<u64>,
    /// Give each row's animated glyph its own frame offset. Default: unset (ui.status_icons.stagger).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stagger: Option<bool>,
}

impl SubagentStatusIconsConfig {
    fn frames(&self, state: SubagentStatus) -> Option<&StatusIconFrames> {
        match state {
            SubagentStatus::Running => &self.running,
            SubagentStatus::Done => &self.done,
            SubagentStatus::Interrupted => &self.interrupted,
        }
        .as_ref()
    }

    /// The configured glyph for `state` at animation `frame`; empty values count as unset.
    pub fn get(&self, state: SubagentStatus, frame: u64) -> Option<&str> {
        self.frames(state).and_then(|frames| frames.frame(frame))
    }

    /// Whether `state` cycles through more than one configured frame.
    pub fn is_animated(&self, state: SubagentStatus) -> bool {
        self.frames(state)
            .is_some_and(StatusIconFrames::is_animated)
    }

    /// The frame delay: this table's own interval, else `inherited`, never
    /// below the shared minimum.
    pub fn animation_interval(&self, inherited: Duration) -> Duration {
        resolve_animation_interval(self.animation_interval_ms, inherited)
    }

    /// Whether rows of this type stagger: this table's own setting, else `inherited`.
    pub fn stagger(&self, inherited: bool) -> bool {
        self.stagger.unwrap_or(inherited)
    }
}

/// Prefix and status glyphs of background shell rows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ShellGlyphsConfig {
    /// Text drawn before each shell row's description. An empty value draws no marker. Default: "$ ".
    pub prefix: String,
    /// Per-state status glyphs of shell rows.
    pub status_icons: ShellStatusIconsConfig,
}

impl Default for ShellGlyphsConfig {
    fn default() -> Self {
        Self {
            prefix: "$ ".into(),
            status_icons: ShellStatusIconsConfig::default(),
        }
    }
}

/// Per-state glyphs of background shell rows. Unset or empty states fall back
/// to the subagent glyph of the matching state, then to the default glyph.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct ShellStatusIconsConfig {
    /// Glyph or animation frames for running shells. Default: unset (the subagent running glyph).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<StatusIconFrames>,
    /// Glyph or animation frames for finished shells. Default: unset (the subagent done glyph).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub done: Option<StatusIconFrames>,
    /// Glyph or animation frames for failed shells. Default: unset ("✗").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<StatusIconFrames>,
    /// Glyph or animation frames for killed shells. Default: unset ("✗").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killed: Option<StatusIconFrames>,
    /// Glyph or animation frames for shells interrupted by a resumed session. Default: unset (the subagent interrupted glyph).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interrupted: Option<StatusIconFrames>,
    /// Delay between animation frames in milliseconds; values below 16 are raised to 16. Default: unset (ui.status_icons.animation_interval_ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_interval_ms: Option<u64>,
    /// Give each row's animated glyph its own frame offset. Default: unset (ui.status_icons.stagger).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stagger: Option<bool>,
}

impl ShellStatusIconsConfig {
    fn frames(&self, state: BackgroundShellStatus) -> Option<&StatusIconFrames> {
        match state {
            BackgroundShellStatus::Running => &self.running,
            BackgroundShellStatus::Done => &self.done,
            BackgroundShellStatus::Failed => &self.failed,
            BackgroundShellStatus::Killed => &self.killed,
            BackgroundShellStatus::Interrupted => &self.interrupted,
        }
        .as_ref()
    }

    /// The configured glyph for `state` at animation `frame`; empty values count as unset.
    pub fn get(&self, state: BackgroundShellStatus, frame: u64) -> Option<&str> {
        self.frames(state).and_then(|frames| frames.frame(frame))
    }

    /// Whether `state` cycles through more than one configured frame.
    pub fn is_animated(&self, state: BackgroundShellStatus) -> bool {
        self.frames(state)
            .is_some_and(StatusIconFrames::is_animated)
    }

    /// The frame delay: this table's own interval, else `inherited`, never
    /// below the shared minimum.
    pub fn animation_interval(&self, inherited: Duration) -> Duration {
        resolve_animation_interval(self.animation_interval_ms, inherited)
    }

    /// Whether rows of this type stagger: this table's own setting, else `inherited`.
    pub fn stagger(&self, inherited: bool) -> bool {
        self.stagger.unwrap_or(inherited)
    }
}

impl SidebarConfig {
    /// True when the config disables every sidebar section.
    pub fn all_sections_disabled(&self) -> bool {
        !self.spaces.enabled && !self.agents.enabled && !self.pull_requests.enabled
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PullRequestsSidebarConfig {
    /// Whether the pull requests section is shown. It shares the lower part of
    /// the sidebar with the agents section, below it when both are enabled.
    pub enabled: bool,
    /// `#rrggbb` or `#rgb` colors of the status glyphs and pull request
    /// numbers; an unset one uses the theme palette.
    pub colors: PullRequestColorsConfig,
}

/// Each color names the herdr-pr-tracker token it matches (`$pr_<name>`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PullRequestColorsConfig {
    /// Merge conflict glyph. Default: theme `red`.
    pub conflict: Option<SidebarTokenColor>,
    /// Approved review glyph. Default: theme `green`.
    pub approved: Option<SidebarTokenColor>,
    /// Changes requested glyph. Default: theme `red`.
    pub changes: Option<SidebarTokenColor>,
    /// Review required glyph. Default: theme `blue`.
    pub review: Option<SidebarTokenColor>,
    /// Unresolved human review threads. Default: theme `yellow`.
    pub human_threads: Option<SidebarTokenColor>,
    /// Unresolved bot review threads. Default: theme `yellow`.
    pub bot_threads: Option<SidebarTokenColor>,
    /// Passing checks glyph and count. Default: theme `green`.
    pub ci_pass: Option<SidebarTokenColor>,
    /// Failing checks glyph. Default: theme `red`.
    pub ci_fail: Option<SidebarTokenColor>,
    /// Running checks glyph. Default: theme `peach`.
    pub ci_run: Option<SidebarTokenColor>,
    /// Merge queue glyph. Default: theme `peach`.
    pub queued: Option<SidebarTokenColor>,
    /// Merged glyph. Default: theme `mauve`.
    pub merged: Option<SidebarTokenColor>,
    /// Pull request number. Default: theme `overlay1`.
    pub id: Option<SidebarTokenColor>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_link_click_parses_every_accepted_form() {
        let parse = |value: &str| -> Result<TokenLinkClick, _> {
            toml::from_str::<SidebarConfig>(&format!("token_link_click = \"{value}\""))
                .map(|config| config.token_link_click.mode())
        };
        assert_eq!(
            SidebarConfig::default().token_link_click.mode(),
            TokenLinkClick::Click
        );
        assert_eq!(parse("click").unwrap(), TokenLinkClick::Click);
        assert_eq!(parse("off").unwrap(), TokenLinkClick::Off);
        assert_eq!(
            parse("ctrl").unwrap(),
            TokenLinkClick::Modifier(KeyModifiers::CONTROL)
        );
        assert_eq!(
            parse("Option").unwrap(),
            TokenLinkClick::Modifier(KeyModifiers::ALT)
        );
        assert_eq!(
            parse("cmd+alt").unwrap(),
            TokenLinkClick::Modifier(KeyModifiers::SUPER | KeyModifiers::ALT)
        );
        for value in ["super", "command", "meta", "hyper", "control+alt"] {
            assert!(
                matches!(parse(value).unwrap(), TokenLinkClick::Modifier(_)),
                "{value}"
            );
        }
        for value in ["shift", "ctrl+shift", "banana", "", "ctrl+", "none"] {
            assert!(parse(value).is_err(), "{value:?} should be rejected");
        }
    }

    #[test]
    fn tree_glyphs_default_to_solid_lines_and_override_per_tree() {
        let config = SidebarConfig::default();
        assert_eq!(config.tree.worktrees, TreeGlyphsConfig::default());
        assert_eq!(config.tree.agents.branch, "├─");
        assert_eq!(config.tree.agents.last, "└─");
        assert_eq!(config.tree.agents.rail, "│");

        let config = toml::from_str::<SidebarConfig>(
            "[tree.worktrees]\nlast = \"╰─\"\n[tree.agents]\nbranch = \"├╌\"\nlast = \"╰╌\"\nrail = \"┆\"\n",
        )
        .unwrap();
        assert_eq!(config.tree.worktrees.branch, "├─");
        assert_eq!(config.tree.worktrees.last, "╰─");
        assert_eq!(config.tree.agents.branch, "├╌");
        assert_eq!(config.tree.agents.last, "╰╌");
        assert_eq!(config.tree.agents.rail, "┆");
    }

    #[test]
    fn subagent_glyphs_default_and_override_individually() {
        let config = SidebarConfig::default();
        assert_eq!(config.subagents.history_icon, "↺");
        assert_eq!(config.subagents.expanded_icon, "▾");
        assert_eq!(config.subagents.collapsed_icon, "▸");

        let config = toml::from_str::<SidebarConfig>(
            "[subagents]\nhistory_icon = \"H\"\ncollapsed_icon = \"+\"\n",
        )
        .unwrap();
        assert_eq!(config.subagents.history_icon, "H");
        assert_eq!(config.subagents.expanded_icon, "▾");
        assert_eq!(config.subagents.collapsed_icon, "+");
    }

    #[test]
    fn subagent_row_glyph_defaults_are_unset() {
        let config = SidebarConfig::default();
        assert_eq!(config.subagents.prefix, "");
        assert_eq!(config.subagents.status_icons, Default::default());
        assert_eq!(config.shells.prefix, "$ ");
        assert_eq!(config.shells.status_icons, Default::default());
        for state in [
            SubagentStatus::Running,
            SubagentStatus::Done,
            SubagentStatus::Interrupted,
        ] {
            assert_eq!(config.subagents.status_icons.get(state, 0), None);
            assert!(!config.subagents.status_icons.is_animated(state));
        }
    }

    #[test]
    fn subagent_status_icons_take_strings_and_arrays() {
        let config = toml::from_str::<SidebarConfig>(
            "[subagents]\nprefix = \"@ \"\n[subagents.status_icons]\nrunning = [\"a\", \"b\", \"c\"]\ndone = \"✓\"\n",
        )
        .unwrap();
        let icons = &config.subagents.status_icons;
        assert_eq!(config.subagents.prefix, "@ ");
        assert_eq!(icons.get(SubagentStatus::Running, 0), Some("a"));
        assert_eq!(icons.get(SubagentStatus::Running, 4), Some("b"));
        assert!(icons.is_animated(SubagentStatus::Running));
        assert_eq!(icons.get(SubagentStatus::Done, 7), Some("✓"));
        assert!(!icons.is_animated(SubagentStatus::Done));
        assert_eq!(icons.get(SubagentStatus::Interrupted, 0), None);
    }

    #[test]
    fn subagent_and_shell_status_icons_count_empty_values_as_unset() {
        let config = toml::from_str::<SidebarConfig>(
            "[subagents.status_icons]\nrunning = \"\"\ndone = []\ninterrupted = [\"\", \"\"]\n[shells.status_icons]\nfailed = \"\"\nkilled = [\"\"]\n",
        )
        .unwrap();
        for state in [
            SubagentStatus::Running,
            SubagentStatus::Done,
            SubagentStatus::Interrupted,
        ] {
            assert_eq!(config.subagents.status_icons.get(state, 0), None);
            assert!(!config.subagents.status_icons.is_animated(state));
        }
        for state in [BackgroundShellStatus::Failed, BackgroundShellStatus::Killed] {
            assert_eq!(config.shells.status_icons.get(state, 0), None);
            assert!(!config.shells.status_icons.is_animated(state));
        }
        let mixed =
            toml::from_str::<SidebarConfig>("[subagents.status_icons]\nrunning = [\"\", \"x\"]\n")
                .unwrap();
        assert_eq!(
            mixed.subagents.status_icons.get(SubagentStatus::Running, 3),
            Some("x")
        );
        assert!(!mixed
            .subagents
            .status_icons
            .is_animated(SubagentStatus::Running));
    }

    #[test]
    fn non_string_status_icon_values_are_rejected() {
        assert!(
            toml::from_str::<SidebarConfig>("[subagents.status_icons]\nrunning = 5\n").is_err()
        );
        assert!(toml::from_str::<SidebarConfig>("[shells.status_icons]\nkilled = 5\n").is_err());
        assert!(toml::from_str::<SidebarConfig>("[shells.status_icons]\ndone = [1, 2]\n").is_err());
    }

    #[test]
    fn shell_prefix_defaults_and_can_be_emptied() {
        let config = toml::from_str::<SidebarConfig>("[shells]\nprefix = \"\"\n").unwrap();
        assert_eq!(config.shells.prefix, "");
        let config = toml::from_str::<SidebarConfig>("[shells]\nprefix = \"> \"\n").unwrap();
        assert_eq!(config.shells.prefix, "> ");
        let config =
            toml::from_str::<SidebarConfig>("[shells.status_icons]\ndone = \"d\"\n").unwrap();
        assert_eq!(config.shells.prefix, "$ ");
    }

    #[test]
    fn each_shell_status_icon_parses() {
        let config = toml::from_str::<SidebarConfig>(
            "[shells.status_icons]\nrunning = [\"r1\", \"r2\"]\ndone = \"d\"\nfailed = \"f\"\nkilled = \"k\"\ninterrupted = \"i\"\n",
        )
        .unwrap();
        let icons = &config.shells.status_icons;
        assert_eq!(icons.get(BackgroundShellStatus::Running, 1), Some("r2"));
        assert!(icons.is_animated(BackgroundShellStatus::Running));
        assert_eq!(icons.get(BackgroundShellStatus::Done, 0), Some("d"));
        assert_eq!(icons.get(BackgroundShellStatus::Failed, 0), Some("f"));
        assert_eq!(icons.get(BackgroundShellStatus::Killed, 0), Some("k"));
        assert_eq!(icons.get(BackgroundShellStatus::Interrupted, 0), Some("i"));
        assert!(!icons.is_animated(BackgroundShellStatus::Killed));
    }

    #[test]
    fn row_status_icon_interval_is_own_inherited_or_floored() {
        let inherited = Duration::from_millis(120);
        let config = toml::from_str::<SidebarConfig>(
            "[subagents.status_icons]\nanimation_interval_ms = 200\n[shells.status_icons]\nanimation_interval_ms = 1\n",
        )
        .unwrap();
        assert_eq!(
            config.subagents.status_icons.animation_interval(inherited),
            Duration::from_millis(200)
        );
        assert_eq!(
            config.shells.status_icons.animation_interval(inherited),
            Duration::from_millis(MIN_STATUS_ICON_ANIMATION_INTERVAL_MS)
        );
        let unset = SidebarConfig::default();
        assert_eq!(
            unset.subagents.status_icons.animation_interval(inherited),
            inherited
        );
        assert_eq!(
            unset
                .shells
                .status_icons
                .animation_interval(Duration::from_millis(2)),
            Duration::from_millis(MIN_STATUS_ICON_ANIMATION_INTERVAL_MS)
        );
    }

    #[test]
    fn row_glyph_config_serializes_status_icons() {
        let config = toml::from_str::<SidebarConfig>(
            "[subagents.status_icons]\nrunning = [\"a\", \"b\"]\ndone = \"d\"\n",
        )
        .unwrap();
        let json = serde_json::to_value(&config).unwrap();
        assert_eq!(
            json["subagents"]["status_icons"]["running"],
            serde_json::json!(["a", "b"])
        );
        assert_eq!(json["subagents"]["status_icons"]["done"], "d");
        assert_eq!(json["shells"]["prefix"], "$ ");
    }

    #[test]
    fn token_link_underline_defaults_on_and_can_be_disabled() {
        assert!(SidebarConfig::default().token_link_underline);
        assert!(
            toml::from_str::<SidebarConfig>("")
                .unwrap()
                .token_link_underline
        );
        assert!(
            !toml::from_str::<SidebarConfig>("token_link_underline = false")
                .unwrap()
                .token_link_underline
        );
    }

    #[test]
    fn token_link_click_round_trips_and_serializes() {
        for value in ["click", "off", "ctrl", "ctrl+alt", "cmd+meta+hyper"] {
            let config: SidebarConfig =
                toml::from_str(&format!("token_link_click = \"{value}\"")).unwrap();
            let round: SidebarConfig = toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
            assert_eq!(round, config, "{value}");
        }
    }

    #[test]
    fn token_link_click_matching_ignores_shift_and_requires_exact_modifiers() {
        let none = KeyModifiers::empty();
        assert!(TokenLinkClick::Click.matches(none));
        assert!(TokenLinkClick::Click.matches(KeyModifiers::SHIFT));
        assert!(!TokenLinkClick::Click.matches(KeyModifiers::CONTROL));
        let ctrl = TokenLinkClick::Modifier(KeyModifiers::CONTROL);
        assert!(!ctrl.matches(none));
        assert!(ctrl.matches(KeyModifiers::CONTROL));
        assert!(ctrl.matches(KeyModifiers::CONTROL | KeyModifiers::SHIFT));
        assert!(!ctrl.matches(KeyModifiers::CONTROL | KeyModifiers::ALT));
        assert!(!TokenLinkClick::Off.matches(none));
    }

    #[test]
    fn documented_sections_example_parses() {
        let config: crate::config::Config = toml::from_str(
            "[ui.sidebar.spaces]\nenabled = true\n\n[ui.sidebar.agents]\nenabled = false\n",
        )
        .unwrap();
        assert!(config.ui.sidebar.spaces.enabled);
        assert!(!config.ui.sidebar.agents.enabled);
        assert!(!config.ui.sidebar.all_sections_disabled());
    }

    #[test]
    fn documented_tree_numbering_example_parses() {
        let config: crate::config::Config = toml::from_str(
            "[ui.sidebar.agents]\nenabled = false\n\n[ui.sidebar.spaces]\nagents = \"expanded\"\nagent_rows = [\n  [\"agent_index_focused\", \"state_icon\", \"tab\"],\n]\n",
        )
        .unwrap();
        assert!(!config.ui.sidebar.agents.enabled);
        assert_eq!(
            config.ui.sidebar.spaces.agent_rows,
            vec![vec![
                AgentSidebarToken::AgentIndexFocused,
                AgentSidebarToken::StateIcon,
                AgentSidebarToken::Tab
            ]]
        );
    }

    #[test]
    fn sections_are_enabled_by_default_and_parse_enabled_false() {
        let config = SidebarConfig::default();
        assert!(config.spaces.enabled && config.agents.enabled);
        assert!(!config.all_sections_disabled());

        let agents: AgentsSidebarConfig = toml::from_str("enabled = false").unwrap();
        assert!(!agents.enabled);
        assert_eq!(agents.rows, AgentsSidebarConfig::default().rows);
        let spaces: SpacesSidebarConfig = toml::from_str("enabled = false\nrow_gap = 1").unwrap();
        assert!(!spaces.enabled);
        assert_eq!(spaces.row_gap, 1);

        let both: SidebarConfig =
            toml::from_str("[agents]\nenabled = false\n[spaces]\nenabled = false").unwrap();
        assert!(both.all_sections_disabled());
        let round: SidebarConfig = toml::from_str(&toml::to_string(&both).unwrap()).unwrap();
        assert_eq!(round, both);
    }

    #[test]
    fn space_agents_default_to_off_with_state_icon_and_tab_rows() {
        let spaces = SpacesSidebarConfig::default();
        assert_eq!(spaces.agents, SpaceAgentsMode::Off);
        assert_eq!(
            spaces.agent_rows,
            vec![vec![AgentSidebarToken::StateIcon, AgentSidebarToken::Tab]]
        );
        let parsed: SpacesSidebarConfig = toml::from_str("row_gap = 1").unwrap();
        assert_eq!(parsed.agents, SpaceAgentsMode::Off);
        assert_eq!(parsed.agent_rows, spaces.agent_rows);
    }

    #[test]
    fn space_agents_parse_modes_and_custom_rows() {
        for (value, mode) in [
            ("off", SpaceAgentsMode::Off),
            ("collapsed", SpaceAgentsMode::Collapsed),
            ("expanded", SpaceAgentsMode::Expanded),
        ] {
            let spaces: SpacesSidebarConfig =
                toml::from_str(&format!("agents = \"{value}\"")).unwrap();
            assert_eq!(spaces.agents, mode);
        }
        let spaces: SpacesSidebarConfig = toml::from_str(
            "agents = \"expanded\"\nagent_rows = [[\"state_icon\", \"tab\", \"agent\"], [\"$task\"]]",
        )
        .unwrap();
        assert_eq!(spaces.agent_rows.len(), 2);
        assert_eq!(
            spaces.agent_rows[1],
            vec![AgentSidebarToken::Custom("task".into())]
        );
        let round: SpacesSidebarConfig =
            toml::from_str(&toml::to_string(&spaces).unwrap()).unwrap();
        assert_eq!(round, spaces);
    }

    #[test]
    fn space_agents_reject_unknown_modes_and_oversized_rows() {
        for value in ["\"always\"", "true", "\"Expanded\""] {
            assert!(
                toml::from_str::<SpacesSidebarConfig>(&format!("agents = {value}")).is_err(),
                "accepted {value}"
            );
        }
        let too_many_rows = std::iter::repeat_n("[\"tab\"]", MAX_SIDEBAR_ROWS + 1)
            .collect::<Vec<_>>()
            .join(",");
        assert!(
            toml::from_str::<SpacesSidebarConfig>(&format!("agent_rows = [{too_many_rows}]"))
                .is_err()
        );
        let too_many_tokens = std::iter::repeat_n("\"tab\"", MAX_SIDEBAR_TOKENS_PER_ROW + 1)
            .collect::<Vec<_>>()
            .join(",");
        assert!(toml::from_str::<SpacesSidebarConfig>(&format!(
            "agent_rows = [[{too_many_tokens}]]"
        ))
        .is_err());
        assert!(toml::from_str::<SpacesSidebarConfig>("agent_rows = [[\"bogus\"]]").is_err());
    }

    #[test]
    fn documented_space_agents_example_parses() {
        let config: crate::config::Config = toml::from_str(
            "[ui.sidebar.spaces]\nagents = \"expanded\"\nagent_rows = [\n  [\"state_icon\", \"tab\"],\n]\n",
        )
        .unwrap();
        assert_eq!(config.ui.sidebar.spaces.agents, SpaceAgentsMode::Expanded);
        assert_eq!(
            config.ui.sidebar.spaces.agent_rows,
            SpacesSidebarConfig::default().agent_rows
        );
    }

    #[test]
    fn space_agents_mode_resolves_effective_expansion() {
        use SpaceAgentsMode::*;
        assert!(!Off.expanded(Some(true)));
        assert!(!Collapsed.expanded(None));
        assert!(Collapsed.expanded(Some(true)));
        assert!(Expanded.expanded(None));
        assert!(!Expanded.expanded(Some(false)));
    }

    #[test]
    fn defaults_match_the_compact_agent_and_existing_space_layouts() {
        let config = SidebarConfig::default();
        assert_eq!(
            config.agents.rows,
            vec![
                vec![
                    AgentSidebarToken::StateIcon,
                    AgentSidebarToken::Machine,
                    AgentSidebarToken::Workspace,
                    AgentSidebarToken::Tab,
                ],
                vec![AgentSidebarToken::Agent],
            ]
        );
        assert!(config.agents.rows_by_agent.is_empty());
        assert_eq!(config.agents.row_gap, 0);
        assert_eq!(
            config.spaces.rows,
            vec![
                vec![SpaceSidebarToken::StateIcon, SpaceSidebarToken::Workspace],
                vec![SpaceSidebarToken::Branch, SpaceSidebarToken::GitStatus],
            ]
        );
        assert_eq!(config.spaces.row_gap, 0);
    }

    #[test]
    fn parses_builtin_and_arbitrary_custom_tokens() {
        let config: crate::config::Config = toml::from_str(
            r#"
[ui.sidebar.agents]
rows = [["state_icon", "agent_index", "workspace"], ["state_text", "agent", "$summary"], ["terminal_title", "terminal_title_stripped", "$terminal_title"]]
row_gap = 1

[ui.sidebar.agents.rows_by_agent]
claude = [["terminal_title_stripped"], ["agent", "$model"]]

[ui.sidebar.spaces]
rows = [["workspace"], ["$jj_status"]]
row_gap = 3
"#,
        )
        .expect("sidebar token config");

        assert_eq!(
            config.ui.sidebar.agents.rows[0],
            vec![
                AgentSidebarToken::StateIcon,
                AgentSidebarToken::AgentIndex,
                AgentSidebarToken::Workspace,
            ]
        );
        assert_eq!(
            config.ui.sidebar.agents.rows[1],
            vec![
                AgentSidebarToken::StateText,
                AgentSidebarToken::Agent,
                AgentSidebarToken::Custom("summary".into()),
            ]
        );
        assert_eq!(
            config.ui.sidebar.agents.rows[2],
            vec![
                AgentSidebarToken::TerminalTitle,
                AgentSidebarToken::TerminalTitleStripped,
                AgentSidebarToken::Custom("terminal_title".into()),
            ]
        );
        assert_eq!(
            config.ui.sidebar.agents.rows_by_agent["claude"],
            vec![
                vec![AgentSidebarToken::TerminalTitleStripped],
                vec![
                    AgentSidebarToken::Agent,
                    AgentSidebarToken::Custom("model".into()),
                ],
            ]
        );
        assert_eq!(config.ui.sidebar.agents.row_gap, 1);
        assert_eq!(
            config.ui.sidebar.spaces.rows[1],
            vec![SpaceSidebarToken::Custom("jj_status".into())]
        );
        assert_eq!(config.ui.sidebar.spaces.row_gap, 3);
    }

    #[test]
    fn parses_occurrence_styles_without_changing_plain_tokens() {
        let config: crate::config::Config = toml::from_str(
            r##"
[ui.sidebar.agents]
rows = [[{ token = "workspace", fg = "#abc", bold = false }, "workspace"], [{ token = "$summary", dim = false }]]

[ui.sidebar.agents.rows_by_agent]
claude = [[{ token = "agent", fg = "#112233", bold = true, dim = false }]]

[ui.sidebar.spaces]
rows = [[{ token = "git_status", fg = "#ff00aa" }], [{ token = "$jj", bold = true }]]
"##,
        )
        .unwrap();

        let (token, style) = config.ui.sidebar.agents.rows[0][0].parts();
        assert_eq!(token, &AgentSidebarToken::Workspace);
        assert_eq!(style.bold, Some(false));
        assert_eq!(
            style.fg.unwrap().ratatui(),
            ratatui::style::Color::Rgb(0xaa, 0xbb, 0xcc)
        );
        assert_eq!(
            config.ui.sidebar.agents.rows[0][1],
            AgentSidebarToken::Workspace
        );

        let (token, style) = config.ui.sidebar.agents.rows_by_agent["claude"][0][0].parts();
        assert_eq!(token, &AgentSidebarToken::Agent);
        assert_eq!(style.bold, Some(true));
        assert_eq!(style.dim, Some(false));

        let (token, style) = config.ui.sidebar.spaces.rows[0][0].parts();
        assert_eq!(token, &SpaceSidebarToken::GitStatus);
        assert_eq!(
            style.fg.unwrap().ratatui(),
            ratatui::style::Color::Rgb(0xff, 0x00, 0xaa)
        );
        let (token, style) = config.ui.sidebar.spaces.rows[1][0].parts();
        assert_eq!(token, &SpaceSidebarToken::Custom("jj".into()));
        assert_eq!(style.bold, Some(true));
    }

    #[test]
    fn conditional_sidebar_rules_round_trip() {
        let input = r##"
[agents]
rows = [[{ token = "machine", fg = "#fff", rules = [{ equals = "Local", fg = "#f00" }, { starts_with = "fed", ignore_case = true, bold = true }] }]]
[agents.rows_by_agent]
pi = [[{ token = "$load", rules = [{ gt = 80, dim = false }, { lt = 20.5, dim = true }] }]]
[spaces]
rows = [[{ token = "$status", rules = [{ contains = "error", bold = true }] }]]
"##;
        let config: SidebarConfig = toml::from_str(input).expect("conditional sidebar config");
        let encoded = toml::to_string(&config).unwrap();
        assert!(encoded.contains("rules"));
        assert_eq!(toml::from_str::<SidebarConfig>(&encoded).unwrap(), config);
    }

    #[test]
    fn conditional_sidebar_rules_reject_invalid_conditions_and_nontext_tokens() {
        for rule in [
            "{ bold = true }",
            "{ equals = 'x', contains = 'x' }",
            "{ regex = 'x' }",
            "{ gt = '80' }",
            "{ equals = 80 }",
            "{ gt = nan }",
            "{ lt = inf }",
            "{ gt = 80, ignore_case = false }",
            "{ equals = 'x', underline = true }",
            "{ equals = 'x', fg = 'red' }",
        ] {
            let input = format!("[agents]\nrows = [[{{ token = 'machine', rules = [{rule}] }}]]");
            assert!(toml::from_str::<SidebarConfig>(&input).is_err(), "{rule}");
        }
        for (section, token) in [
            ("agents", "state_icon"),
            ("spaces", "state_icon"),
            ("spaces", "git_status"),
        ] {
            let input = format!(
                "[{section}]\nrows = [[{{ token = '{token}', rules = [{{ equals = 'x' }}] }}]]"
            );
            assert!(toml::from_str::<SidebarConfig>(&input).is_err());
        }
        for count in [16, 17] {
            let rules = std::iter::repeat_n("{ equals = 'x' }", count)
                .collect::<Vec<_>>()
                .join(",");
            let input = format!("[agents]\nrows = [[{{ token = 'machine', rules = [{rules}] }}]]");
            assert_eq!(toml::from_str::<SidebarConfig>(&input).is_ok(), count == 16);
        }
    }

    #[test]
    fn rejects_invalid_occurrence_styles() {
        for entry in [
            r##"{ token = "workspace", fg = "red" }"##,
            r##"{ token = "workspace", fg = "#abcd" }"##,
            r##"{ token = "workspace", underline = true }"##,
        ] {
            let input = format!("[ui.sidebar.agents]\nrows = [[{entry}]]\n");
            assert!(
                toml::from_str::<crate::config::Config>(&input).is_err(),
                "accepted {entry}"
            );
        }
    }

    #[test]
    fn rejects_unknown_bare_and_malformed_custom_tokens() {
        for token in ["summary", "$", "$bad.name"] {
            let input = format!("[ui.sidebar.agents]\\nrows = [[\"{token}\"]]\\n");
            assert!(toml::from_str::<crate::config::Config>(&input).is_err());
        }
    }

    #[test]
    fn agent_index_focused_token_parses_serializes_and_rejects_misspellings() {
        let config: crate::config::Config =
            toml::from_str("[ui.sidebar.agents]\nrows = [[\"agent_index_focused\", \"agent\"]]\n")
                .expect("agent_index_focused parses");
        assert_eq!(
            config.ui.sidebar.agents.rows[0],
            vec![
                AgentSidebarToken::AgentIndexFocused,
                AgentSidebarToken::Agent
            ]
        );
        assert_eq!(
            serde_json::to_string(&AgentSidebarToken::AgentIndexFocused).unwrap(),
            "\"agent_index_focused\""
        );
        let reparsed: crate::config::Config = toml::from_str(&format!(
            "[ui.sidebar.agents]\nrows = [[{}]]\n",
            serde_json::to_string(&AgentSidebarToken::AgentIndexFocused).unwrap()
        ))
        .expect("serialized token parses back");
        assert_eq!(
            reparsed.ui.sidebar.agents.rows[0],
            vec![AgentSidebarToken::AgentIndexFocused]
        );

        let error = toml::from_str::<crate::config::Config>(
            "[ui.sidebar.agents]\nrows = [[\"agent_index_focussed\"]]\n",
        )
        .expect_err("misspelled token is a config error")
        .to_string();
        assert!(error.contains("unknown sidebar token"), "{error}");
    }

    #[test]
    fn rejects_oversized_sidebar_layouts() {
        let too_many_rows = std::iter::repeat_n("[\"agent\"]", MAX_SIDEBAR_ROWS + 1)
            .collect::<Vec<_>>()
            .join(",");
        let input = format!("[ui.sidebar.agents]\nrows = [{too_many_rows}]\n");
        assert!(toml::from_str::<crate::config::Config>(&input).is_err());

        let too_many_tokens = std::iter::repeat_n("\"workspace\"", MAX_SIDEBAR_TOKENS_PER_ROW + 1)
            .collect::<Vec<_>>()
            .join(",");
        let input = format!("[ui.sidebar.spaces]\nrows = [[{too_many_tokens}]]\n");
        assert!(toml::from_str::<crate::config::Config>(&input).is_err());

        let input = format!("[ui.sidebar.agents.rows_by_agent]\nclaude = [{too_many_rows}]\n");
        assert!(toml::from_str::<crate::config::Config>(&input).is_err());
    }

    #[test]
    fn accepts_every_canonical_agent_override_key() {
        let agents = Agent::ALL;
        let entries = agents
            .iter()
            .map(|agent| format!("{} = [[\"agent\"]]", crate::detect::agent_label(*agent)))
            .collect::<Vec<_>>()
            .join("\n");
        let input = format!("[ui.sidebar.agents.rows_by_agent]\n{entries}\n");
        let config: crate::config::Config = toml::from_str(&input).expect("canonical keys");

        assert_eq!(config.ui.sidebar.agents.rows_by_agent.len(), agents.len());
    }

    #[test]
    fn rejects_alias_case_whitespace_and_unknown_override_keys() {
        for key in ["claude-code", "Claude", "' claude '", "unknown"] {
            let input = format!("[ui.sidebar.agents.rows_by_agent]\n{key} = [[\"agent\"]]\n");
            assert!(
                toml::from_str::<crate::config::Config>(&input).is_err(),
                "accepted key {key:?}"
            );
        }
    }

    fn parse_space_row_token(token: &str) -> Result<SpaceSidebarToken, String> {
        toml::from_str::<SpacesSidebarConfig>(&format!("rows = [[{token}]]"))
            .map(|config| config.rows[0][0].clone())
            .map_err(|error| error.to_string())
    }

    #[test]
    fn index_format_parses_around_the_placeholder() {
        for (format, before, after) in [("[{}]", "[", "]"), ("{}.", "", "."), ("{}", "", "")] {
            let token =
                parse_space_row_token(&format!("{{token = \"index\", format = \"{format}\"}}"))
                    .unwrap();
            assert_eq!(
                token.index_format(),
                Some(&PlaceholderTemplate {
                    before: before.into(),
                    after: after.into()
                }),
                "{format}"
            );
            let round: SpacesSidebarConfig = toml::from_str(
                &toml::to_string(&SpacesSidebarConfig {
                    rows: vec![vec![token.clone()]],
                    ..Default::default()
                })
                .unwrap(),
            )
            .unwrap();
            assert_eq!(round.rows[0][0], token, "{format}");
        }
    }

    #[test]
    fn plain_index_token_has_no_format() {
        let token = parse_space_row_token("\"index\"").unwrap();
        assert_eq!(token, SpaceSidebarToken::Index);
        assert_eq!(token.index_format(), None);
        let styled = parse_space_row_token("{token = \"index\", bold = true}").unwrap();
        assert_eq!(styled.index_format(), None);
    }

    #[test]
    fn invalid_index_formats_are_rejected_with_their_messages() {
        let placeholder = "exactly one `{}`";
        for (format, message) in [
            ("#", placeholder),
            ("{}{}", placeholder),
            ("{x}", placeholder),
            ("{}}", placeholder),
            ("{ {}", placeholder),
            ("{}0123456789abcde", "at most 16 characters"),
            ("{}\\n", "control characters"),
        ] {
            let error =
                parse_space_row_token(&format!("{{token = \"index\", format = \"{format}\"}}"))
                    .unwrap_err();
            assert!(error.contains(message), "{format:?}: {error}");
        }
        // Exactly 16 characters is fine.
        assert!(
            parse_space_row_token("{token = \"index\", format = \"{}0123456789abcd\"}").is_ok()
        );
    }

    #[test]
    fn format_is_rejected_on_other_tokens() {
        let error = parse_space_row_token("{token = \"workspace\", format = \"{}:\"}").unwrap_err();
        assert!(
            error.contains("only supported on the `index` token"),
            "{error}"
        );
        let agent = toml::from_str::<AgentsSidebarConfig>(
            "rows = [[{token = \"workspace\", format = \"{}:\"}]]",
        )
        .unwrap_err()
        .to_string();
        assert!(
            agent.contains("only supported on the `index` token"),
            "{agent}"
        );
    }

    fn parse_agent_row_token(token: &str) -> Result<AgentSidebarToken, String> {
        toml::from_str::<AgentsSidebarConfig>(&format!("rows = [[{token}]]"))
            .map(|config| config.rows[0][0].clone())
            .map_err(|error| error.to_string())
    }

    #[test]
    fn tab_stripped_name_round_trips() {
        let token = parse_agent_row_token("\"tab_stripped\"").unwrap();
        assert_eq!(token, AgentSidebarToken::TabStripped);
        assert_eq!(token.tab_prefix(), None);
        let config = AgentsSidebarConfig {
            rows: vec![vec![token.clone()]],
            ..Default::default()
        };
        assert!(toml::to_string(&config)
            .unwrap()
            .contains("\"tab_stripped\""));
        let round: AgentsSidebarConfig =
            toml::from_str(&toml::to_string(&config).unwrap()).unwrap();
        assert_eq!(round.rows[0][0], token);
    }

    #[test]
    fn tab_stripped_prefix_parses_and_round_trips() {
        for (prefix, before, after) in [
            ("{}| ", "", "| "),
            ("[{}] ", "[", "] "),
            ("{}    \u{f0142} \u{2502} ", "", "    \u{f0142} \u{2502} "),
        ] {
            let token = parse_agent_row_token(&format!(
                "{{token = \"tab_stripped\", prefix = \"{prefix}\"}}"
            ))
            .unwrap();
            assert_eq!(
                token.tab_prefix(),
                Some(&PlaceholderTemplate {
                    before: before.into(),
                    after: after.into()
                })
            );
            let round: AgentsSidebarConfig = toml::from_str(
                &toml::to_string(&AgentsSidebarConfig {
                    rows: vec![vec![token.clone()]],
                    ..Default::default()
                })
                .unwrap(),
            )
            .unwrap();
            assert_eq!(round.rows[0][0], token, "{prefix}");
        }
    }

    #[test]
    fn invalid_tab_prefixes_are_rejected_with_their_messages() {
        let placeholder = "`tab_stripped` prefix must contain exactly one `{}`";
        for (prefix, message) in [
            ("| ", placeholder),
            ("{}{}", placeholder),
            ("{x}", placeholder),
            (
                "{}0123456789abcdef0123456789abcdef",
                "at most 32 characters",
            ),
            ("{}\\n", "control characters"),
        ] {
            let error = parse_agent_row_token(&format!(
                "{{token = \"tab_stripped\", prefix = \"{prefix}\"}}"
            ))
            .unwrap_err();
            assert!(error.contains(message), "{prefix:?}: {error}");
        }
        // Exactly 32 characters is fine.
        assert!(parse_agent_row_token(
            "{token = \"tab_stripped\", prefix = \"{}0123456789abcdef0123456789abcd\"}"
        )
        .is_ok());
    }

    #[test]
    fn prefix_is_rejected_on_other_tokens() {
        for token in ["tab", "workspace"] {
            let error =
                parse_agent_row_token(&format!("{{token = \"{token}\", prefix = \"{{}}| \"}}"))
                    .unwrap_err();
            assert!(
                error.contains("only supported on the `tab_stripped` token"),
                "{error}"
            );
        }
        let space = parse_space_row_token("{token = \"index\", prefix = \"{}| \"}").unwrap_err();
        assert!(
            space.contains("only supported on the `tab_stripped` token"),
            "{space}"
        );
    }

    #[test]
    fn focused_style_parses_and_round_trips() {
        let token = parse_space_row_token(
            "{token = \"index\", focused = {bold = false, fg = \"#8763c8\"}}",
        )
        .unwrap();
        assert_eq!(
            token.focused_style(),
            Some(SidebarTokenStyle {
                fg: Some(SidebarTokenColor {
                    r: 0x87,
                    g: 0x63,
                    b: 0xc8
                }),
                bold: Some(false),
                dim: None,
            })
        );
        let round: SpacesSidebarConfig = toml::from_str(
            &toml::to_string(&SpacesSidebarConfig {
                rows: vec![vec![token.clone()]],
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(round.rows[0][0], token);
        assert_eq!(
            parse_space_row_token("\"index\"").unwrap().focused_style(),
            None
        );
    }

    #[test]
    fn focused_style_parses_and_round_trips_on_agent_tokens() {
        let token = parse_agent_row_token(
            "{token = \"agent_index\", fg = \"#714fb0\", focused = {bold = true, fg = \"#c6a6ff\"}}",
        )
        .unwrap();
        assert_eq!(
            token.focused_style(),
            Some(SidebarTokenStyle {
                fg: Some(SidebarTokenColor {
                    r: 0xc6,
                    g: 0xa6,
                    b: 0xff
                }),
                bold: Some(true),
                dim: None,
            })
        );
        let round: AgentsSidebarConfig = toml::from_str(
            &toml::to_string(&AgentsSidebarConfig {
                rows: vec![vec![token.clone()]],
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(round.rows[0][0], token);
        assert_eq!(
            parse_agent_row_token("\"tab\"").unwrap().focused_style(),
            None
        );
    }

    #[test]
    fn focused_style_rejects_unknown_keys() {
        assert!(parse_space_row_token("{token = \"index\", focused = {italic = true}}").is_err());
        assert!(parse_agent_row_token("{token = \"tab\", focused = {italic = true}}").is_err());
    }

    #[test]
    fn row_status_icons_stagger_inherits_unless_set() {
        let config: SidebarConfig = toml::from_str(
            "[subagents.status_icons]\nstagger = true\n[shells.status_icons]\nstagger = false\n",
        )
        .expect("sidebar config");
        assert!(config.subagents.status_icons.stagger(false));
        assert!(!config.shells.status_icons.stagger(true));
        let unset = SidebarConfig::default();
        assert!(unset.subagents.status_icons.stagger(true));
        assert!(!unset.shells.status_icons.stagger(false));
        assert!(
            toml::from_str::<SidebarConfig>("[shells.status_icons]\nstagger = \"no\"\n").is_err()
        );
    }
}
