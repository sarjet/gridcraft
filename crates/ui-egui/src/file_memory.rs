//! File memory and row formats for the left-hand file list.
//!
//! `memory.yaml` stores the files opened before, newest first, and `setting.yaml` stores the row
//! formats: for the files currently open (`local.opened`) and for the history (`local.history`)
//! each item has a `name` template for its first line and a `dir` template for its second, gray
//! directory line; `local.display.warning-mdi` turns the open-time warning message box off;
//! `local.display.filespace` holds the dock side, auto-hide delay and row margin; `local.path`
//! names folders for the `{path.<name>}` placeholders; `local.favourite.list` lists favourite
//! files (with optional colours and wildcards) read at startup; and `reload-hint` sets the blink
//! of the reload notice. Both are small, user-editable YAML files, so they are read here by hand,
//! leniently and without a YAML dependency: a missing or malformed field falls back to its
//! default instead of failing the whole file, and hostile input never panics. The earlier
//! one-line form `opened: "{fne:<10} [{dir}]"` is still read and split into the two lines.
//!
//! This module writes nothing to disk. Its filesystem reads are [`path_key`] asking the OS to
//! canonicalise a path that actually exists and [`favourite_files`] resolving favourite patterns
//! against the disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The first-line template used when `setting.yaml` does not provide one: the file name.
pub const DEFAULT_NAME_FORMAT: &str = "{fne}";

/// The second-line template used when `setting.yaml` does not provide one: the bracketed folder,
/// indented by two spaces. Leading whitespace in the template is kept (only trailing whitespace is
/// trimmed), so a custom `dir` template controls its own indentation.
pub const DEFAULT_DIR_FORMAT: &str = "  [{dir}]";

/// The most entries kept in the history by [`remember`] (the user asked for five).
pub const MAX_HISTORY: usize = 5;

/// The most favourite files kept by [`remember_favourite`]; older ones beyond it are not added.
pub const MAX_FAVOURITE: usize = 100;

/// The largest padding width a format spec may ask for. A wider spec is treated as malformed (so
/// its placeholder stays visible) instead of letting a mistyped or hostile template ask the UI to
/// allocate an enormous string.
const MAX_PADDING: usize = 10_000;

/// The two visible lines of one list item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowFormat {
    /// `local.opened: {name: "...", dir: "..."}` (or `local.history`): one template per line. An
    /// empty `dir` leaves the second line out.
    Lines { name: String, dir: String },
    /// The earlier one-line form `local.opened: "{fne:<10} [{dir}]"`, still read: the rendered row
    /// is split at its directory into the name line and the gray directory line.
    OneLine(String),
}

impl Default for RowFormat {
    fn default() -> Self {
        Self::Lines { name: DEFAULT_NAME_FORMAT.to_string(), dir: DEFAULT_DIR_FORMAT.to_string() }
    }
}

impl RowFormat {
    /// The name line and, when the row has one, the directory line for `path`.
    ///
    /// The name line is trimmed. The directory line keeps its leading whitespace (it is part of
    /// the template, so `dir: "  [{dir}]"` indents the folder by two spaces) and has trailing
    /// whitespace trimmed; a template that renders only whitespace leaves the line out. A bare
    /// relative file has no folder, so its directory line is left out even when the template has
    /// brackets around `{dir}`.
    pub fn lines(&self, path: &str) -> (String, Option<String>) {
        match self {
            RowFormat::Lines { name, dir } => {
                let name = format_entry(name, path).trim().to_string();
                let dir = if format_entry("{dir}", path).is_empty() { String::new() } else { format_entry(dir, path).trim_end().to_string() };
                let dir = (!dir.trim().is_empty()).then_some(dir);
                (name, dir)
            }
            RowFormat::OneLine(template) => split_entry(template, path),
        }
    }

    /// The item's accessible name and hover text: its visible lines on one line.
    pub fn label(&self, path: &str) -> String {
        let (name, dir) = self.lines(path);
        match dir {
            Some(dir) => format!("{name} {dir}"),
            None => name,
        }
    }
}

/// Where the file list is docked (`local.display.filespace.dock`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dock {
    /// Left of the sheet (the default).
    #[default]
    Left,
    /// Right of the sheet.
    Right,
}

impl Dock {
    /// `"left"` or `"right"` (a `l`/`r` shorthand is accepted); anything else is `None`.
    pub fn parse(value: &str) -> Option<Dock> {
        match value.trim().to_ascii_lowercase().as_str() {
            "left" | "l" => Some(Dock::Left),
            "right" | "r" => Some(Dock::Right),
            _ => None,
        }
    }

    /// The spelling `ui.fileList.settings.filespace.dock` reports.
    pub fn id(self) -> &'static str {
        match self {
            Dock::Left => "left",
            Dock::Right => "right",
        }
    }
}

/// The spacing around each row of the file list (`local.display.filespace.margin`), in logical
/// pixels, in CSS order: top, right, bottom, left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowMargin {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

impl RowMargin {
    /// Whether all four sides are zero (no extra spacing).
    pub fn is_zero(self) -> bool {
        self.top == 0 && self.right == 0 && self.bottom == 0 && self.left == 0
    }
}

/// The largest margin side accepted from `filespace.margin`, in logical pixels. A bigger value is
/// clamped here so a typo or hostile number cannot push the list off the window.
const MAX_MARGIN: u32 = 200;

/// The file list's place, auto-hide and row spacing (`local.display.filespace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filespace {
    /// Which side of the sheet the list is docked on.
    pub dock: Dock,
    /// Collapse the list after this many milliseconds without the pointer in it; 0 keeps it
    /// open (`hidetime` in seconds in `setting.yaml`; 0 disables the auto-hide).
    pub hide_after_ms: u64,
    /// Space around each list item (`margin` in `setting.yaml`), in logical pixels.
    pub margin: RowMargin,
}

impl Default for Filespace {
    fn default() -> Self {
        Self { dock: Dock::Left, hide_after_ms: 0, margin: RowMargin::default() }
    }
}

/// The longest auto-hide delay accepted from `hidetime`, in seconds (one hour): a bigger value is
/// clamped here, so a mistyped or hostile number cannot keep a timer alive forever.
pub const MAX_HIDE_SECONDS: f64 = 3600.0;

/// The reload notice's blink (`reload-hint: [on_ms, off_ms, count]`): show for `on_ms`, hide for
/// `off_ms`, repeated `count` times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReloadHint {
    pub on_ms: u64,
    pub off_ms: u64,
    pub count: u32,
}

impl Default for ReloadHint {
    fn default() -> Self {
        Self { on_ms: 100, off_ms: 400, count: 3 }
    }
}

/// The accepted range of `on_ms` in `reload-hint`.
const RELOAD_ON_MS: (u64, u64) = (1, 10_000);
/// The accepted range of `off_ms` in `reload-hint`.
const RELOAD_OFF_MS: (u64, u64) = (0, 10_000);
/// The accepted range of `count` in `reload-hint`.
const RELOAD_COUNT: (u32, u32) = (0, 50);

/// One entry of `local.favourite.list`, as written in `setting.yaml`: a file pattern (possibly
/// with `{path.<name>}` and `{pwd}` placeholders and `*`/`?` wildcards) and optional colours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavouriteItem {
    /// The file pattern (`file`), with placeholders and wildcards not expanded yet.
    pub file: String,
    /// The text colour (`fontcolor`) as written; parse with [`parse_hex_color`].
    pub font_color: Option<String>,
    /// The background colour (`backcolor`) as written; parse with [`parse_hex_color`].
    pub back_color: Option<String>,
}

/// One favourite file resolved against the disk by [`favourite_files`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FavouriteFile {
    /// The file's path, expanded and resolved to an existing file.
    pub path: String,
    /// The text colour parsed from `fontcolor`, if it was a valid hex colour.
    pub font_color: Option<[u8; 3]>,
    /// The background colour parsed from `backcolor`, if it was a valid hex colour.
    pub back_color: Option<[u8; 3]>,
}

/// Row formats and display settings read from `setting.yaml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formats {
    /// The open-file list (`local.opened`).
    pub opened: RowFormat,
    /// The history list (`local.history`).
    pub history: RowFormat,
    /// The pinned favourite rows (`local.favourite`): the row templates. The files they list
    /// come from `favourite_list` (and, for favourites starred in the app, from `memory.yaml`).
    pub favourite: RowFormat,
    /// `local.display.warning-mdi`: show the open-time warning message box. `false` skips the
    /// message box and leaves the warnings to the non-blocking notice in the info bar.
    pub warning_mdi: bool,
    /// `local.display.filespace`: the list's dock side, auto-hide delay and row margin.
    pub filespace: Filespace,
    /// `reload-hint` (top level, `local.reload-hint` or `local.display.reload-hint`): the blink
    /// of the reload notice.
    pub reload_hint: ReloadHint,
    /// `local.path`: named folders for the `{path.<name>}` placeholders, in file order.
    pub paths: Vec<(String, String)>,
    /// `local.favourite.list`: favourite file patterns and colours, in file order (at most
    /// [`MAX_FAVOURITE`] kept).
    pub favourite_list: Vec<FavouriteItem>,
}

impl Default for Formats {
    fn default() -> Self {
        Self {
            opened: RowFormat::default(),
            history: RowFormat::default(),
            favourite: RowFormat::default(),
            warning_mdi: true,
            filespace: Filespace::default(),
            reload_hint: ReloadHint::default(),
            paths: Vec::new(),
            favourite_list: Vec::new(),
        }
    }
}

/// The state remembered in `memory.yaml`: the closed-file history (newest first), the pinned
/// favourite files (in the order they were added) and the file list's remembered width.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub history: Vec<String>,
    /// Favourite files in the order they were added; a newly starred file goes at the end.
    pub favourite: Vec<String>,
    /// The file list's last dragged width in points (`filespace.width`); `None` uses the default.
    pub filespace_width: Option<u32>,
}

/// One value of the small mapping tree read from `setting.yaml`.
#[derive(Clone, Debug)]
enum Node {
    /// The raw text after `key:` on a block line: still quoted, with any inline comment. Read
    /// with [`parse_value`] (or as a flow mapping when it starts with `{`).
    Raw(String),
    /// A scalar already decoded from a flow mapping (`{name: "{fne}"}`).
    Value(String),
    /// A mapping: `key:` with indented children, or a `{...}` flow mapping read from a [`Node::Raw`].
    Map(Vec<(String, Node)>),
    /// A sequence: `key:` with indented `- item` lines, or a `[...]` flow sequence read from a
    /// [`Node::Raw`].
    Seq(Vec<Node>),
}

/// Parse a user-edited `setting.yaml` leniently.
///
/// Reads the `local:` mapping:
///
/// ```text
/// local:
///   display:
///     warning-mdi: false
///   opened:
///     name: "{fne}"
///     dir:  "  [{dir}]"
///   history:
///     name: "{fne}"
///     dir:  "  [{dir}]"
/// ```
///
/// Comments, blank lines, quoted and unquoted scalars and inline comments are handled. Words
/// after `#` are a comment only outside quotes and when preceded by whitespace, so `#` inside a
/// quoted format or a plain Windows path stays part of the value. Each field falls back to its
/// default on its own when it is missing or malformed; an explicitly quoted empty string is a
/// valid format (`dir: ""` leaves the directory line out). Unknown sections and keys are ignored.
/// The earlier one-line form (`opened: "{fne:<10} [{dir}]"`) is still accepted and split at
/// `{dir}`; flow mappings (`local: {opened: {name: ..., dir: ...}}`) are accepted as well.
///
/// Also reads the display settings: `local.display.filespace.margin` (1, 2 or 4 numbers),
/// `reload-hint` at the top level or under `local` / `local.display` (`[on_ms, off_ms, count]`),
/// `local.path` (named folders for `{path.<name>}`) and `local.favourite.list` (favourite file
/// patterns with optional `fontcolor`/`backcolor`).
pub fn parse_settings(text: &str) -> Formats {
    let text = strip_bom(text);
    let lines: Vec<(usize, &str)> = logical_lines(text).collect();
    let mut pos = 0;
    let root = parse_block_map(&lines, &mut pos, lines.first().map_or(0, |line| line.0));
    let mut formats = Formats::default();
    // The top-level `reload-hint` is the least specific spelling; the ones inside `local` and
    // `local.display` override it field by field, whatever their order in the file.
    if let Some(hint) = last_entry(&root, "reload-hint") {
        apply_reload_hint(hint, &mut formats.reload_hint);
    }
    if let Some(local) = last_entry(&root, "local").and_then(map_entries) {
        apply_local_map(&local, &mut formats);
    }
    formats
}

/// Reads the mapping whose keys sit at `indent`, starting at `*pos`. Keys with nothing after the
/// colon take the following, more indented lines as their mapping (or as their sequence, when the
/// first one is a `- item` line); a stray deeper line is skipped.
fn parse_block_map(lines: &[(usize, &str)], pos: &mut usize, indent: usize) -> Vec<(String, Node)> {
    let mut out: Vec<(String, Node)> = Vec::new();
    while *pos < lines.len() {
        let (line_indent, content) = lines[*pos];
        if line_indent < indent {
            break;
        }
        if line_indent > indent {
            // A line deeper than the mapping it would belong to: skip it rather than lose the
            // fields that follow.
            *pos += 1;
            continue;
        }
        let Some((key, raw)) = split_key_value(content) else {
            *pos += 1;
            continue;
        };
        *pos += 1;
        let raw = raw.trim_start();
        if raw.is_empty() || raw.starts_with('#') {
            if *pos < lines.len() && lines[*pos].0 > indent {
                let child_indent = lines[*pos].0;
                if is_sequence_item(lines[*pos].1) {
                    out.push((key, Node::Seq(parse_block_sequence(lines, pos, child_indent))));
                } else {
                    out.push((key, Node::Map(parse_block_map(lines, pos, child_indent))));
                }
            } else {
                out.push((key, Node::Raw(String::new())));
            }
        } else {
            out.push((key, Node::Raw(raw.to_string())));
        }
    }
    out
}

/// The text after a `-` sequence indicator, when `content` starts one (`-` alone or `- `).
fn sequence_item_rest(content: &str) -> Option<&str> {
    let rest = content.strip_prefix('-')?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then_some(rest)
}

/// Reads a block sequence whose `- item` lines sit at `indent`, starting at `*pos`. An item is a
/// flow mapping (`- {file: "..."}`), a block mapping (`- file: "..."` with the other keys on the
/// following, more indented lines) or a scalar (`- 100`).
fn parse_block_sequence(lines: &[(usize, &str)], pos: &mut usize, indent: usize) -> Vec<Node> {
    let mut out = Vec::new();
    while *pos < lines.len() {
        let (line_indent, content) = lines[*pos];
        if line_indent < indent {
            break;
        }
        if line_indent > indent {
            *pos += 1;
            continue;
        }
        let Some(rest) = sequence_item_rest(content) else { break };
        *pos += 1;
        let rest = rest.trim_start();
        if rest.starts_with('{') {
            let chars: Vec<char> = rest.chars().collect();
            if let Some((entries, _)) = parse_flow_map(&chars, 0) {
                out.push(Node::Map(entries));
            }
            continue;
        }
        if let Some((key, raw)) = split_key_value(rest) {
            // `- key: value` starts a block mapping; the following, more indented lines add keys.
            let raw = raw.trim_start();
            let mut entries: Vec<(String, Node)> = Vec::new();
            if raw.is_empty() || raw.starts_with('#') {
                entries.push((key, Node::Raw(String::new())));
            } else {
                entries.push((key, Node::Raw(raw.to_string())));
            }
            while *pos < lines.len() && lines[*pos].0 > indent {
                let child_indent = lines[*pos].0;
                let more = parse_block_map(lines, pos, child_indent);
                if more.is_empty() {
                    // parse_block_map already moved past the line it could not read.
                    continue;
                }
                entries.extend(more);
            }
            out.push(Node::Map(entries));
            continue;
        }
        if let Some(value) = parse_value(rest) {
            out.push(Node::Value(value));
        }
    }
    out
}

/// The last value for `key` (YAML takes the last duplicate key).
fn last_entry<'a>(entries: &'a [(String, Node)], key: &str) -> Option<&'a Node> {
    entries.iter().rev().find(|(name, _)| name == key).map(|(_, node)| node)
}

/// The mapping entries of `node`: a block mapping, or a `{...}` flow mapping in a raw value.
fn map_entries(node: &Node) -> Option<Vec<(String, Node)>> {
    match node {
        Node::Map(entries) => Some(entries.clone()),
        Node::Raw(raw) if raw.trim_start().starts_with('{') => {
            let chars: Vec<char> = raw.trim_start().chars().collect();
            parse_flow_map(&chars, 0).map(|(entries, _)| entries)
        }
        _ => None,
    }
}

/// The scalar a node holds, unquoted and without an inline comment. Flow sequences and mappings
/// are not scalars.
fn scalar_value(node: &Node) -> Option<String> {
    match node {
        Node::Raw(raw) => parse_value(raw),
        Node::Value(value) => Some(value.clone()),
        Node::Map(_) | Node::Seq(_) => None,
    }
}

/// The items of a sequence node: a block sequence, or a `[...]` flow sequence in a raw value.
fn sequence_entries(node: &Node) -> Option<Vec<Node>> {
    match node {
        Node::Seq(items) => Some(items.clone()),
        Node::Raw(raw) if raw.trim_start().starts_with('[') => {
            let chars: Vec<char> = raw.trim_start().chars().collect();
            parse_flow_sequence_nodes(&chars, 0).map(|(items, _)| items)
        }
        _ => None,
    }
}

/// The scalar items of a sequence node, in order; non-scalar items are left out.
fn sequence_scalars(node: &Node) -> Option<Vec<String>> {
    let items = sequence_entries(node)?;
    Some(items.iter().filter_map(scalar_value).collect())
}

/// Parse a `{key: value, ...}` flow mapping into nodes. Nested flow mappings and sequences are
/// read as mappings and sequences; an unterminated tail ends the map without losing entries read
/// so far.
fn parse_flow_map(chars: &[char], start: usize) -> Option<(Vec<(String, Node)>, usize)> {
    let mut i = start;
    while i < chars.len() && chars[i] != '{' {
        i += 1;
    }
    if i == chars.len() {
        return None;
    }
    i += 1;
    let mut entries: Vec<(String, Node)> = Vec::new();
    loop {
        i = skip_ws(chars, i);
        match chars.get(i) {
            None => break,
            Some('}') => {
                i += 1;
                break;
            }
            Some(',') => {
                i += 1;
                continue;
            }
            _ => {}
        }
        let Some((key, next)) = parse_flow_key(chars, i) else {
            break;
        };
        i = skip_ws(chars, next);
        if chars.get(i) != Some(&':') {
            i = skip_flow_entry(chars, i);
            continue;
        }
        i = skip_ws(chars, i + 1);
        match chars.get(i) {
            Some('{') => match parse_flow_map(chars, i) {
                Some((children, next)) => {
                    entries.push((key, Node::Map(children)));
                    i = next;
                }
                None => break,
            },
            Some('[') => match parse_flow_sequence_nodes(chars, i) {
                Some((items, next)) => {
                    entries.push((key, Node::Seq(items)));
                    i = next;
                }
                None => break,
            },
            Some('"') | Some('\'') => match parse_quoted(chars, i) {
                Some((value, next)) => {
                    entries.push((key, Node::Value(value)));
                    i = next;
                }
                None => break,
            },
            _ => {
                let (value, next) = parse_flow_scalar(chars, i);
                if let Some(value) = value {
                    entries.push((key, Node::Value(value)));
                }
                i = next;
            }
        }
        i = skip_flow_entry(chars, i);
    }
    Some((entries, i))
}

/// Parse a `[item, ...]` flow sequence into nodes. Items may be scalars, flow mappings or nested
/// flow sequences; an unterminated sequence ends at the end of input without losing the items
/// read so far.
fn parse_flow_sequence_nodes(chars: &[char], start: usize) -> Option<(Vec<Node>, usize)> {
    let mut i = start;
    while i < chars.len() && chars[i] != '[' {
        i += 1;
    }
    if i == chars.len() {
        return None;
    }
    i += 1;
    let mut items: Vec<Node> = Vec::new();
    loop {
        i = skip_ws(chars, i);
        match chars.get(i) {
            None => break,
            Some(']') => {
                i += 1;
                break;
            }
            Some(',') => {
                i += 1;
                continue;
            }
            Some('#') => break,
            Some('{') => match parse_flow_map(chars, i) {
                Some((entries, next)) => {
                    items.push(Node::Map(entries));
                    i = next;
                }
                None => break,
            },
            Some('[') => match parse_flow_sequence_nodes(chars, i) {
                Some((nested, next)) => {
                    items.push(Node::Seq(nested));
                    i = next;
                }
                None => break,
            },
            Some('"') | Some('\'') => match parse_quoted(chars, i) {
                Some((value, next)) => {
                    items.push(Node::Value(value));
                    i = next;
                }
                None => break,
            },
            Some(_) => {
                let (value, next) = parse_flow_scalar(chars, i);
                if let Some(value) = value {
                    items.push(Node::Value(value));
                }
                i = next;
            }
        }
        i = skip_flow_entry(chars, i);
    }
    Some((items, i))
}

/// Apply `local.display`, `local.path`, `local.favourite.list`, `local.reload-hint` and the
/// `local.opened` / `local.history` / `local.favourite` row formats to `formats`.
fn apply_local_map(local: &[(String, Node)], formats: &mut Formats) {
    for (key, node) in local {
        match key.as_str() {
            "opened" | "history" => {
                let row = match key.as_str() {
                    "opened" => &mut formats.opened,
                    _ => &mut formats.history,
                };
                *row = row_format_from_node(node);
            }
            "favourite" => {
                formats.favourite = row_format_from_node(node);
                if let Some(entries) = map_entries(node)
                    && let Some(list) = last_entry(&entries, "list")
                {
                    formats.favourite_list = parse_favourite_list(list);
                }
            }
            "reload-hint" => apply_reload_hint(node, &mut formats.reload_hint),
            "path" => apply_paths(node, &mut formats.paths),
            _ => {}
        }
    }
    // `display` is applied after the rest, so `local.display.reload-hint` keeps overriding
    // `local.reload-hint` even when the display block is written above it.
    for (key, node) in local {
        if key != "display" {
            continue;
        }
        let Some(entries) = map_entries(node) else { continue };
        for (key, node) in &entries {
            match key.as_str() {
                "warning-mdi" => {
                    if let Some(value) = scalar_value(node)
                        && let Some(on) = parse_bool(&value)
                    {
                        formats.warning_mdi = on;
                    }
                }
                "filespace" => apply_filespace(node, &mut formats.filespace),
                "reload-hint" => apply_reload_hint(node, &mut formats.reload_hint),
                _ => {}
            }
        }
    }
}

/// `local.display.filespace`: `dock: left|right`, `hidetime: <seconds>` (0 = no auto-hide) and
/// `margin: [...]`. Each key falls back to its default on its own when missing or malformed.
fn apply_filespace(node: &Node, filespace: &mut Filespace) {
    let Some(entries) = map_entries(node) else { return };
    for (key, node) in &entries {
        match key.as_str() {
            "dock" => {
                if let Some(value) = scalar_value(node)
                    && let Some(dock) = Dock::parse(&value)
                {
                    filespace.dock = dock;
                }
            }
            "hidetime" => {
                if let Some(value) = scalar_value(node)
                    && let Ok(seconds) = value.trim().parse::<f64>()
                    && seconds.is_finite()
                {
                    let seconds = seconds.clamp(0.0, MAX_HIDE_SECONDS);
                    filespace.hide_after_ms = (seconds * 1000.0).round() as u64;
                }
            }
            "margin" => apply_margin(node, &mut filespace.margin),
            _ => {}
        }
    }
}

/// Parse an integer setting value: an optional sign and decimal digits, nothing else.
fn parse_integer(text: &str) -> Option<i128> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<i128>().ok()
}

/// `local.display.filespace.margin`: `[top, right, bottom, left]` in logical pixels (CSS order).
/// One value sets all sides, two set `[vertical, horizontal]`, four set each side; any other
/// count keeps the default zeros. Each side is clamped to `0..=MAX_MARGIN`, and a negative or
/// non-numeric entry counts as zero.
fn apply_margin(node: &Node, margin: &mut RowMargin) {
    let Some(values) = sequence_scalars(node) else { return };
    let side = |value: &str| parse_integer(value).map_or(0, |n| n.clamp(0, i128::from(MAX_MARGIN)) as u32);
    *margin = match values.len() {
        1 => {
            let all = side(&values[0]);
            RowMargin { top: all, right: all, bottom: all, left: all }
        }
        2 => {
            let vertical = side(&values[0]);
            let horizontal = side(&values[1]);
            RowMargin { top: vertical, right: horizontal, bottom: vertical, left: horizontal }
        }
        4 => RowMargin { top: side(&values[0]), right: side(&values[1]), bottom: side(&values[2]), left: side(&values[3]) },
        _ => RowMargin::default(),
    };
}

/// `reload-hint: [on_ms, off_ms, count]`: each present, numeric field replaces the matching field
/// of `hint`, clamped to its accepted range. A missing or non-numeric field keeps the value it
/// had, and a non-sequence value changes nothing.
fn apply_reload_hint(node: &Node, hint: &mut ReloadHint) {
    let Some(values) = sequence_scalars(node) else { return };
    if let Some(on) = values.first().and_then(|value| parse_integer(value)) {
        hint.on_ms = on.clamp(i128::from(RELOAD_ON_MS.0), i128::from(RELOAD_ON_MS.1)) as u64;
    }
    if let Some(off) = values.get(1).and_then(|value| parse_integer(value)) {
        hint.off_ms = off.clamp(i128::from(RELOAD_OFF_MS.0), i128::from(RELOAD_OFF_MS.1)) as u64;
    }
    if let Some(count) = values.get(2).and_then(|value| parse_integer(value)) {
        hint.count = count.clamp(i128::from(RELOAD_COUNT.0), i128::from(RELOAD_COUNT.1)) as u32;
    }
}

/// `local.path`: a mapping of placeholder names to folder values. A repeated key replaces the
/// earlier value in place, so the last one wins as with other settings.
fn apply_paths(node: &Node, paths: &mut Vec<(String, String)>) {
    let Some(entries) = map_entries(node) else { return };
    for (key, node) in &entries {
        let Some(value) = scalar_value(node) else { continue };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(existing) = paths.iter_mut().find(|(name, _)| name == key) {
            existing.1 = value;
        } else {
            paths.push((key.to_string(), value));
        }
    }
}

/// `local.favourite.list`: a sequence of `{file, fontcolor, backcolor}` mappings (a block sequence
/// of flow mappings or block mappings, or a flow sequence). Entries without a non-empty `file`
/// are skipped, and at most [`MAX_FAVOURITE`] entries are kept.
fn parse_favourite_list(node: &Node) -> Vec<FavouriteItem> {
    let Some(items) = sequence_entries(node) else { return Vec::new() };
    let mut out = Vec::new();
    for item in &items {
        if out.len() >= MAX_FAVOURITE {
            break;
        }
        let Some(entries) = map_entries(item) else { continue };
        let mut file: Option<String> = None;
        let mut font_color: Option<String> = None;
        let mut back_color: Option<String> = None;
        for (key, node) in &entries {
            let Some(value) = scalar_value(node) else { continue };
            match key.as_str() {
                "file" => file = Some(value),
                "fontcolor" | "font-color" | "fontColor" | "font_color" => font_color = Some(value),
                "backcolor" | "back-color" | "backColor" | "back_color" => back_color = Some(value),
                _ => {}
            }
        }
        let Some(file) = file else { continue };
        if file.trim().is_empty() {
            continue;
        }
        out.push(FavouriteItem { file, font_color, back_color });
    }
    out
}

/// One of `local.opened` / `local.history`: a `name`/`dir` mapping, or the earlier one-line scalar.
fn row_format_from_node(node: &Node) -> RowFormat {
    match node {
        Node::Map(_) => row_format_from_entries(&map_entries(node).unwrap_or_default()),
        Node::Raw(raw) if raw.trim_start().starts_with('{') => row_format_from_entries(&map_entries(node).unwrap_or_default()),
        Node::Raw(raw) => match parse_value(raw) {
            Some(template) => RowFormat::OneLine(template),
            None => RowFormat::default(),
        },
        // A scalar decoded from a flow mapping: a string value is an earlier one-line template.
        Node::Value(template) => RowFormat::OneLine(template.clone()),
        // A sequence is not a row format; keep the defaults.
        Node::Seq(_) => RowFormat::default(),
    }
}

/// The `name` and `dir` keys of a row mapping; each missing or malformed key keeps its default.
fn row_format_from_entries(entries: &[(String, Node)]) -> RowFormat {
    let mut name = DEFAULT_NAME_FORMAT.to_string();
    let mut dir = DEFAULT_DIR_FORMAT.to_string();
    for (key, node) in entries {
        let Some(value) = scalar_value(node) else { continue };
        match key.as_str() {
            "name" => name = value,
            "dir" => dir = value,
            _ => {}
        }
    }
    RowFormat::Lines { name, dir }
}

/// Read a YAML-style boolean: `true`/`false` (and the usual yes/no, on/off, 1/0 spellings).
fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

/// The default `setting.yaml` written when the file does not exist.
///
/// It starts with `local:`, the display settings (including the row margin) and the `name`/`dir`
/// row formats with the user's sample comments, shows a commented example of
/// `local.favourite.list` and `local.path`, sets the default top-level `reload-hint`, and ends
/// with notes about the placeholders. It parses back to [`Formats::default`].
pub fn default_settings_yaml() -> String {
    const SAMPLE_COMMENT: &str = r#"# diag.xlsx  [c:\abc], {fn}表示文件名,{e}表示拓展名,{fne}表示文件名.ext,{dir}表示文件目录"#;
    let mut yaml = String::from("local:\n");
    yaml.push_str("  display:\n");
    yaml.push_str("    filespace:\n");
    yaml.push_str("      dock: left # 已打开的文件这个工作区放左边或右边（left | right）\n");
    yaml.push_str("      hidetime: 0 # 秒；大于 0 时，鼠标离开文件区这么久后自动收起，移到文件区自动展开（0 不自动收起）\n");
    yaml.push_str("      margin: [0, 0, 0, 0] # 每个列表项四周的间距（逻辑像素）：[上, 右, 下, 左]；也可写 1 个或 2 个值\n");
    yaml.push_str("    warning-mdi: true # 设为 false 时不显示打开文件时的警告框（警告仍显示在顶部提示条）\n");
    yaml.push_str("  opened:\n");
    yaml.push_str("    name: \"");
    yaml.push_str(DEFAULT_NAME_FORMAT);
    yaml.push_str("\" # diag.xlsx\n");
    yaml.push_str("    dir:  \"");
    yaml.push_str(DEFAULT_DIR_FORMAT);
    yaml.push_str("\" ");
    yaml.push_str(SAMPLE_COMMENT);
    yaml.push('\n');
    yaml.push_str("  history:\n");
    yaml.push_str("    name: \"");
    yaml.push_str(DEFAULT_NAME_FORMAT);
    yaml.push_str("\"\n");
    yaml.push_str("    dir:  \"");
    yaml.push_str(DEFAULT_DIR_FORMAT);
    yaml.push_str("\"\n");
    yaml.push_str("\n# local.favourite formats the pinned favourite rows below History (the same name/dir\n");
    yaml.push_str("# templates as above). The favourite files themselves are remembered in memory.yaml:\n");
    yaml.push_str("# star a file under Open files or History to append it there; unstar it to take it back out.\n");
    yaml.push_str("  favourite:\n");
    yaml.push_str("    name: \"{fne}\"\n");
    yaml.push_str("    dir:  \"");
    yaml.push_str(DEFAULT_DIR_FORMAT);
    yaml.push_str("\"\n");
    yaml.push_str("# local.favourite.list adds favourite files read at startup: 'file' is a path or pattern\n");
    yaml.push_str("# (with * / ? wildcards in the file name), 'fontcolor' and 'backcolor' are #rrggbb colours.\n");
    yaml.push_str("#   list:\n");
    yaml.push_str("#     - { file: \"{path.drive1}\\\\e*.xlsx\", fontcolor: \"#000000\", backcolor: \"#009933\" }\n");
    yaml.push_str("#     - { file: \"{pwd}/e3.xlsx\", backcolor: \"#009933\" }\n");
    yaml.push_str("# local.path names the folders used by {path.<name>} in favourite list entries:\n");
    yaml.push_str("#   path:\n");
    yaml.push_str("#     drive1: d:\\\\drive1\n");
    yaml.push_str("#     drive2: d:\\\\drive2\n");
    yaml.push_str("\n# local.display.warning-mdi: false hides the warning message box shown when a file opens\n");
    yaml.push_str("# (its warnings stay in the notice bar above the sheet).\n");
    yaml.push_str("# local.opened formats the open-file list; local.history formats the history list. Each\n");
    yaml.push_str("# item has two lines: 'name' is the file name line and 'dir' the gray directory line\n");
    yaml.push_str("# (\"\" leaves it out). Leading spaces in 'dir' are kept, so the gray line can be indented.\n");
    yaml.push_str("# Placeholders: {fn} = file name, {e} = extension without the dot, {fne} = file name with\n");
    yaml.push_str("# extension, {dir} = containing folder. Padding uses Python-style specs, e.g. {fne:<10}.\n");
    yaml.push_str("# The earlier one-line form 'opened: \"{fne:<10} [{dir}]\"' is still accepted and split at {dir}.\n");
    yaml.push_str("\n# reload-hint: how the reload notice blinks: [on_ms, off_ms, count] (also accepted under\n");
    yaml.push_str("# local.reload-hint and local.display.reload-hint, which override this top-level value).\n");
    yaml.push_str("reload-hint: [100, 400, 3]\n");
    yaml
}

/// Parse a user-edited `memory.yaml` leniently.
///
/// Reads the top-level sections:
///
/// ```text
/// history:            # closed files, newest first (at most MAX_HISTORY kept)
///   - c:\abc\def\note.xlsx
/// favourite:          # pinned favourite files, in the order they were added
///   - c:\abc\def\note2.xlsx
/// filespace:          # the file list's remembered width
///   width: 320
/// ```
///
/// Block sequence items (`  - path`) and the inline form (`history: [a, b]`) are supported, with
/// comments, blank lines, quoted scalars (double-quoted YAML escapes and single-quoted `''`) and
/// plain scalars. An indentless block sequence (items at column zero under `history:`) is
/// accepted too, since YAML allows it. Unknown keys and sections are ignored. Duplicates are kept
/// as stored; [`remember`], [`forget`], [`remember_favourite`] and [`forget_favourite`] handle
/// deduplication and limits. Never panics.
pub fn parse_memory(text: &str) -> Memory {
    let text = strip_bom(text);
    let mut memory = Memory::default();
    #[derive(Clone, Copy, PartialEq)]
    enum Section {
        None,
        History,
        Favourite,
        Filespace,
    }
    let mut section = Section::None;
    let mut item_indent: Option<usize> = None;
    for (indent, content) in logical_lines(text) {
        // `history:` / `favourite:` may be followed by a block sequence at the same indentation as
        // the key.
        if matches!(section, Section::History | Section::Favourite)
            && indent == 0
            && matches!(item_indent, None | Some(0))
            && is_sequence_item(content)
        {
            item_indent = Some(0);
            push_sequence_item(&mut memory, section == Section::Favourite, content);
            continue;
        }
        if indent == 0 {
            section = Section::None;
            item_indent = None;
            let Some((key, raw)) = split_key_value(content) else {
                continue;
            };
            let value = raw.trim_start();
            match key.as_str() {
                "history" | "favourite" => {
                    let favourite = key == "favourite";
                    if favourite {
                        memory.favourite.clear();
                    } else {
                        memory.history.clear();
                    }
                    section = if favourite { Section::Favourite } else { Section::History };
                    if value.starts_with('[') {
                        let items = parse_flow_sequence(value);
                        if favourite {
                            memory.favourite = items;
                        } else {
                            memory.history = items;
                        }
                        section = Section::None;
                    }
                }
                "filespace" => {
                    if value.starts_with('{') {
                        memory.filespace_width = parse_filespace_width(value);
                    } else if value.is_empty() || value.starts_with('#') {
                        section = Section::Filespace;
                    }
                }
                _ => {}
            }
            continue;
        }
        match section {
            Section::History | Section::Favourite => {
                match item_indent {
                    None => {
                        if !is_sequence_item(content) {
                            continue;
                        }
                        item_indent = Some(indent);
                    }
                    Some(expected) if indent > expected => continue,
                    Some(expected) if indent < expected => {
                        section = Section::None;
                        continue;
                    }
                    Some(_) => {}
                }
                push_sequence_item(&mut memory, section == Section::Favourite, content);
            }
            Section::Filespace => {
                if let Some((key, raw)) = split_key_value(content)
                    && key == "width"
                    && let Some(points) = parse_value(raw).and_then(|s| s.trim().parse::<f64>().ok())
                {
                    memory.filespace_width = width_from_points(points);
                }
            }
            Section::None => {}
        }
    }
    memory.history.truncate(MAX_HISTORY);
    memory.favourite.truncate(MAX_FAVOURITE);
    memory
}

/// The remembered width from `filespace.width`: a finite positive width in points, rounded and
/// clamped to something a panel can use (80..8000); anything else keeps the default.
fn width_from_points(points: f64) -> Option<u32> {
    (points.is_finite() && points > 0.0).then(|| points.round().clamp(80.0, 8000.0) as u32)
}

/// `filespace: {width: 320}` (an inline flow mapping): its `width` key, if any.
fn parse_filespace_width(text: &str) -> Option<u32> {
    let inner = text.trim().strip_prefix('{')?.split('}').next()?;
    for part in inner.split(',') {
        let Some((key, value)) = part.split_once(':') else {
            continue;
        };
        if key.trim() != "width" {
            continue;
        }
        let value = value.split('#').next().unwrap_or("").trim().trim_matches('"').trim_matches('\'');
        if let Ok(points) = value.parse::<f64>() {
            return width_from_points(points);
        }
    }
    None
}

/// Serialize memory exactly in the requested block style, e.g.
///
/// ```text
/// history:
///   - c:\abc\def\note.xlsx
///   - c:\abc\def\note2.xlsx
/// favourite:
///   - c:\abc\def\pinned.xlsx
/// filespace:
///   width: 320
/// ```
///
/// An empty history is `history: []\n`; an empty favourite list and a missing width are left out.
/// Ordinary Windows paths stay plain scalars with their backslashes literal; a value is
/// double-quoted and escaped only when it cannot be a safe YAML plain scalar (a comment or
/// mapping marker, a leading indicator, surrounding whitespace, a control character, or text a
/// YAML loader would read as a number or boolean). The output always round-trips through
/// [`parse_memory`].
pub fn render_memory(memory: &Memory) -> String {
    let mut out = String::new();
    render_path_list(&mut out, "history", &memory.history);
    if !memory.favourite.is_empty() {
        render_path_list(&mut out, "favourite", &memory.favourite);
    }
    if let Some(width) = memory.filespace_width {
        out.push_str("filespace:\n  width: ");
        out.push_str(&width.to_string());
        out.push('\n');
    }
    out
}

/// One `key:` list of paths in memory.yaml (block style; `key: []` when empty).
fn render_path_list(out: &mut String, key: &str, paths: &[String]) {
    if paths.is_empty() {
        out.push_str(key);
        out.push_str(": []\n");
        return;
    }
    out.push_str(key);
    out.push_str(":\n");
    for path in paths {
        out.push_str("  - ");
        out.push_str(&yaml_scalar(path));
        out.push('\n');
    }
}

/// Render one row label from a format template and a file path.
///
/// Placeholders are `{fn}` (file name without extension), `{e}` (extension without the dot),
/// `{fne}` (file name with extension, or the file name when there is none) and `{dir}` (parent
/// directory without a trailing separator; a root keeps its separator and a bare relative file
/// name has an empty directory). After `:` a Python-style format spec may give an optional fill
/// character, an alignment (`<`, `>`, `^`) and a width, for example `{fne:<10}`, `{fn:>8}` or
/// `{dir:^20}`. Width alone (`{fn:10}`) left-aligns like Python does for strings. Padding counts
/// characters, never bytes, and a value wider than the width is never truncated.
///
/// Unknown placeholders, and placeholders whose spec is not understood, stay in the output
/// literally so a mistake in `setting.yaml` is visible. `{{` and `}}` are literal braces. The
/// original directory spelling (separator direction, `..`, repeated separators inside a name) is
/// kept; trailing separators are ignored the way [`std::path::Path`] ignores them. Windows and
/// POSIX paths are both understood on every target, and no template or path can panic.
pub fn format_entry(template: &str, path: &str) -> String {
    let (dir, name) = split_display_path(path);
    let (stem, extension) = split_extension(name);
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::with_capacity(template.len() + name.len());
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' if chars.get(i + 1) == Some(&'{') => {
                out.push('{');
                i += 2;
            }
            '}' if chars.get(i + 1) == Some(&'}') => {
                out.push('}');
                i += 2;
            }
            '{' => {
                let close = (i + 1..chars.len()).find(|&j| chars[j] == '}');
                match close {
                    Some(close) => {
                        let inner: String = chars[i + 1..close].iter().collect();
                        match render_placeholder(&inner, stem, extension, name, dir) {
                            Some(rendered) => out.push_str(&rendered),
                            None => {
                                for ch in &chars[i..=close] {
                                    out.push(*ch);
                                }
                            }
                        }
                        i = close + 1;
                    }
                    None => {
                        out.push('{');
                        i += 1;
                    }
                }
            }
            ch => {
                out.push(ch);
                i += 1;
            }
        }
    }
    out
}

/// Splits a formatted row into its two lines for the list: the file name first, then (in gray)
/// the directory, so both belong to the same item.
///
/// A template that spells the lines itself with a newline (`"{fne}\n  [{dir}]"`) uses them as
/// written: the first non-empty line is the name, the rest join the gray line. A one-line template
/// containing `{dir}` (the default `"{fne:<10} [{dir}]"` included) is split at the rendered
/// directory, keeping a bracket around it when the template had one; whitespace left at the join
/// is dropped. A template with no directory (`"{fn}.{e}"`) yields one line and no `dir`.
pub fn split_entry(template: &str, path: &str) -> (String, Option<String>) {
    let rendered = format_entry(template, path);
    if rendered.contains('\n') {
        let mut lines = rendered.lines().map(str::trim).filter(|line| !line.is_empty());
        let name = lines.next().unwrap_or_default().to_string();
        let rest: Vec<&str> = lines.collect();
        return (name, (!rest.is_empty()).then(|| rest.join(" ")));
    }
    if let Some((start, end)) = dir_placeholder(template) {
        let dir = format_entry("{dir}", path);
        if !dir.is_empty() {
            // Render what comes before and after the `{dir}` placeholder separately, so a file
            // name that happens to contain the directory text cannot move the split point.
            let mut head = format_entry(&template[..start], path).trim_end().to_string();
            let mut tail = format_entry(&template[end..], path).trim_start().to_string();
            let mut open = false;
            if head.ends_with('[') {
                open = true;
                head.truncate(head.len() - 1);
                head = head.trim_end().to_string();
            }
            let mut close = false;
            if tail.starts_with(']') {
                close = true;
                tail = tail[1..].trim_start().to_string();
            }
            let dir_line = format!("{}{}{}", if open { "[" } else { "" }, dir, if close { "]" } else { "" });
            let name = match (head.is_empty(), tail.is_empty()) {
                (true, true) => String::new(),
                (true, false) => tail,
                (false, true) => head,
                (false, false) => format!("{head} {tail}"),
            };
            if !name.is_empty() && !dir_line.is_empty() {
                return (name, Some(dir_line));
            }
        }
    }
    (rendered.trim().to_string(), None)
}

/// Where the first `{dir}` placeholder (with or without a format spec) sits in `template`:
/// its byte range, braces included.
fn dir_placeholder(template: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(relative) = template[from..].find("{dir") {
        let start = from + relative;
        let after = template.get(start + 4..)?;
        if after.starts_with('}') || after.starts_with(':') {
            let end = start + 4 + after.find('}')? + 1;
            return Some((start, end));
        }
        from = start + 4;
    }
    None
}

/// One canonical identity for "same path" checks.
///
/// If the path exists, its canonical form is returned. Otherwise separators are normalised to
/// `/` (repeated separators collapse and a trailing separator is ignored, except on a root) and on
/// Windows ASCII letters are lowercased, so the same path with another slash direction or casing
/// counts as one. Empty input gives an empty key. Never panics.
///
/// [`remember`] and [`forget`] use this key. On wasm there is no local filesystem to
/// canonicalise, so the normalised form is used there.
pub fn path_key(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical.to_string_lossy().into_owned();
    }
    normalized_path_key(path)
}

/// Move/add `path` to the front of `history`, keeping one entry per [`path_key`].
///
/// The entry is stored with the spelling passed in. Existing entries that name the same path are
/// dropped, remaining duplicates in the history are collapsed keeping their first occurrence, and
/// the list is cut to [`MAX_HISTORY`] entries. An empty path is ignored. Nothing is persisted by
/// this function; the caller writes `memory.yaml`.
pub fn remember(history: &mut Vec<String>, path: &str) {
    if path.is_empty() {
        return;
    }
    let key = path_key(path);
    let mut seen = HashSet::new();
    let mut next = Vec::with_capacity(history.len().min(MAX_HISTORY - 1) + 1);
    next.push(path.to_string());
    seen.insert(key);
    for entry in history.iter() {
        if next.len() == MAX_HISTORY {
            break;
        }
        let entry_key = path_key(entry);
        if seen.insert(entry_key) {
            next.push(entry.clone());
        }
    }
    *history = next;
}

/// Remove every entry whose [`path_key`] equals the key of `path`.
pub fn forget(history: &mut Vec<String>, path: &str) {
    let key = path_key(path);
    history.retain(|entry| path_key(entry) != key);
}

/// Append `path` to the end of `favourite` unless it is already there (by [`path_key`]). Returns
/// whether it was added. An empty path, or a list already at [`MAX_FAVOURITE`], adds nothing; the
/// entry is stored with the spelling passed in. Nothing is persisted here; the caller writes
/// `memory.yaml`.
pub fn remember_favourite(favourite: &mut Vec<String>, path: &str) -> bool {
    if path.is_empty() || favourite.len() >= MAX_FAVOURITE {
        return false;
    }
    let key = path_key(path);
    if favourite.iter().any(|entry| path_key(entry) == key) {
        return false;
    }
    favourite.push(path.to_string());
    true
}

/// Remove every favourite entry whose [`path_key`] equals the key of `path`. Returns whether
/// anything was removed.
pub fn forget_favourite(favourite: &mut Vec<String>, path: &str) -> bool {
    let key = path_key(path);
    let before = favourite.len();
    favourite.retain(|entry| path_key(entry) != key);
    favourite.len() != before
}

// ---------------------------------------------------------------------------
// Favourite list: colours, placeholder expansion and disk resolution
// ---------------------------------------------------------------------------

/// Parse a hex colour such as `#009933`, `009933`, `#09f` or `09f` (case-insensitive, surrounding
/// whitespace ignored) into its RGB channels. Anything else returns `None`.
pub fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let hex = text.strip_prefix('#').unwrap_or(text);
    let bytes = hex.as_bytes();
    let digit = |byte: u8| char::from(byte).to_digit(16).map(|value| value as u8);
    match bytes.len() {
        3 => Some([digit(bytes[0])? * 17, digit(bytes[1])? * 17, digit(bytes[2])? * 17]),
        6 => Some([digit(bytes[0])? * 16 + digit(bytes[1])?, digit(bytes[2])? * 16 + digit(bytes[3])?, digit(bytes[4])? * 16 + digit(bytes[5])?]),
        _ => None,
    }
}

/// Expand the placeholders in a favourite path template: `{path.<name>}` becomes the value of
/// `name` in `paths`, and `{pwd}` becomes `pwd`. A placeholder with no matching value stays in the
/// output literally so the missing setting is visible; forward slashes are kept as written (the
/// caller normalises them for matching).
pub fn expand_pattern(template: &str, paths: &[(String, String)], pwd: &str) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::with_capacity(template.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{'
            && let Some(close) = (i + 1..chars.len()).find(|&j| chars[j] == '}')
        {
            let inner: String = chars[i + 1..close].iter().collect();
            if inner == "pwd" {
                out.push_str(pwd);
                i = close + 1;
                continue;
            }
            if let Some(key) = inner.strip_prefix("path.")
                && let Some((_, value)) = paths.iter().rev().find(|(name, _)| name == key)
            {
                out.push_str(value);
                i = close + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Resolve `local.favourite.list` against the disk, in file order.
///
/// Each item's `file` has its `{path.<name>}` and `{pwd}` placeholders expanded; `/` is turned
/// into the target's path separator, and a relative path is resolved against `pwd`. An item
/// without a wildcard is kept when it names an existing file; an item whose final component has
/// `*` or `?` wildcards (any run of characters / one character, matched case-insensitively) is
/// expanded against its parent folder, with matches sorted by file name. Wildcards in the folder
/// part are skipped, as are missing folders and entries without a valid `file`; unreadable
/// entries are ignored. Duplicates of a path already included (by [`path_key`]) are dropped, and
/// at most [`MAX_FAVOURITE`] files are returned. Colours are parsed with [`parse_hex_color`]; an
/// invalid colour is `None`.
pub fn favourite_files(formats: &Formats, pwd: &Path) -> Vec<FavouriteFile> {
    let pwd_text = pwd.to_string_lossy().into_owned();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<FavouriteFile> = Vec::new();
    for item in &formats.favourite_list {
        if out.len() >= MAX_FAVOURITE {
            break;
        }
        let expanded = expand_pattern(&item.file, &formats.paths, &pwd_text);
        let pattern = native_separators(&expanded);
        let font_color = item.font_color.as_deref().and_then(parse_hex_color);
        let back_color = item.back_color.as_deref().and_then(parse_hex_color);
        let mut matches: Vec<PathBuf> = Vec::new();
        if has_wildcard(&pattern) {
            let pattern_path = Path::new(&pattern);
            let Some(file_pattern) = pattern_path.file_name().and_then(|name| name.to_str()) else { continue };
            let folder = pattern_path.parent().unwrap_or_else(|| Path::new(""));
            if has_wildcard(&folder.to_string_lossy()) {
                // Only the final component may contain wildcards.
                continue;
            }
            let folder = resolve_against(pwd, folder);
            let Ok(entries) = std::fs::read_dir(&folder) else { continue };
            let mut found: Vec<(String, PathBuf)> = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                if wildcard_match(file_pattern, name) {
                    found.push((name.to_string(), path));
                }
            }
            found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.0.cmp(&b.0)));
            matches.extend(found.into_iter().map(|(_, path)| path));
        } else {
            let path = resolve_against(pwd, Path::new(&pattern));
            if path.is_file() {
                matches.push(path);
            }
        }
        for path in matches {
            if out.len() >= MAX_FAVOURITE {
                break;
            }
            let text = path.to_string_lossy().into_owned();
            let key = path_key(&text);
            if key.is_empty() || !seen.insert(key) {
                continue;
            }
            out.push(FavouriteFile { path: text, font_color, back_color });
        }
    }
    out
}

/// The pattern with path separators in the target's form: `/` becomes `\` on Windows and `\`
/// becomes `/` elsewhere, so a setting written on one platform still matches on another.
fn native_separators(pattern: &str) -> String {
    if cfg!(windows) { pattern.replace('/', "\\") } else { pattern.replace('\\', "/") }
}

/// Whether a pattern contains a `*` or `?` wildcard.
fn has_wildcard(text: &str) -> bool {
    text.contains('*') || text.contains('?')
}

/// Match `name` against a final-component pattern where `*` matches any run of characters
/// (including none) and `?` matches one character. The comparison is case-insensitive so the
/// result does not depend on the filesystem's case rules.
fn wildcard_match(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let mut p = 0;
    let mut n = 0;
    let mut star: Option<usize> = None;
    let mut retry = 0;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            retry = n;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            retry += 1;
            n = retry;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// `path` as-is when it is absolute, otherwise joined under `pwd` (the exe folder).
fn resolve_against(pwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if path.as_os_str().is_empty() {
        pwd.to_path_buf()
    } else {
        pwd.join(path)
    }
}

// ---------------------------------------------------------------------------
// YAML subset: scalar helpers
// ---------------------------------------------------------------------------

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Every non-blank, non-comment line as `(indent, trimmed content)`, with CRLF and a BOM handled.
fn logical_lines(text: &str) -> impl Iterator<Item = (usize, &str)> + '_ {
    text.lines().filter_map(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return None;
        }
        let indent = line.chars().take_while(|&ch| ch == ' ' || ch == '\t').count();
        Some((indent, trimmed))
    })
}

fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

/// Split `content` (already trimmed) into its key and the raw text after the first colon. A
/// quoted key is unquoted. Returns `None` on a line without a key.
fn split_key_value(content: &str) -> Option<(String, &str)> {
    let content = content.trim();
    if content.is_empty() {
        return None;
    }
    if content.starts_with('"') || content.starts_with('\'') {
        let chars: Vec<char> = content.chars().collect();
        let (key, end) = parse_quoted(&chars, 0)?;
        let rest: String = chars[end..].iter().collect();
        let after = content[content.len() - rest.len()..].trim_start();
        let value = after.strip_prefix(':')?;
        return Some((key, value));
    }
    let colon = content.find(':')?;
    let key = content[..colon].trim();
    if key.is_empty() {
        return None;
    }
    Some((key.to_string(), &content[colon + 1..]))
}

fn parse_quoted(chars: &[char], start: usize) -> Option<(String, usize)> {
    match chars.get(start) {
        Some('"') => parse_double_quoted(chars, start),
        Some('\'') => parse_single_quoted(chars, start),
        _ => None,
    }
}

/// Parse a YAML double-quoted scalar at `start` (which must be `"`), returning the string and the
/// index just past the closing quote. Escapes are decoded; an escape this parser does not know
/// (for example `\d` in a carelessly quoted Windows path) keeps its backslash and letter, so a
/// quoted path is only damaged by the escapes YAML really defines.
fn parse_double_quoted(chars: &[char], start: usize) -> Option<(String, usize)> {
    if chars.get(start) != Some(&'"') {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '"' {
            return Some((out, i + 1));
        }
        if ch != '\\' {
            out.push(ch);
            i += 1;
            continue;
        }
        i += 1;
        let escape = *chars.get(i)?;
        match escape {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '/' => out.push('/'),
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            'x' | 'u' | 'U' => {
                let digits = match escape {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                if let Some((decoded, end)) = parse_unicode_escape(chars, i, escape, digits) {
                    out.push(decoded);
                    i = end;
                    continue;
                }
                out.push('\\');
                out.push(escape);
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
        i += 1;
    }
    None
}

/// Decode `\xNN`, `\uNNNN` or `\UNNNNNNNN`; `letter_index` is the index of the escape letter.
/// A `\u` high surrogate followed by a `\u` low surrogate is combined. `None` means the escape is
/// malformed (not enough hex digits, or not a Unicode scalar), and the caller keeps it literal.
fn parse_unicode_escape(chars: &[char], letter_index: usize, letter: char, digits: usize) -> Option<(char, usize)> {
    let (value, next) = read_hex_value(chars, letter_index + 1, digits)?;
    if letter == 'u' && (0xD800..=0xDBFF).contains(&value) {
        let low_start = next + 2;
        if chars.get(next) == Some(&'\\')
            && chars.get(next + 1) == Some(&'u')
            && let Some((low, low_end)) = read_hex_value(chars, low_start, 4)
            && (0xDC00..=0xDFFF).contains(&low)
        {
            let combined = 0x10000 + ((value - 0xD800) << 10) + (low - 0xDC00);
            return char::from_u32(combined).map(|ch| (ch, low_end));
        }
        return None;
    }
    char::from_u32(value).map(|ch| (ch, next))
}

/// Read exactly `digits` hexadecimal digits starting at `start`, returning the value and the index
/// just past them. Any non-hex digit or a short tail fails.
fn read_hex_value(chars: &[char], start: usize, digits: usize) -> Option<(u32, usize)> {
    let end = start.checked_add(digits)?;
    let slice = chars.get(start..end)?;
    let mut value = 0u32;
    for &ch in slice {
        let digit = ch.to_digit(16)?;
        value = value.checked_mul(16)?.checked_add(digit)?;
    }
    Some((value, end))
}

/// Parse a YAML single-quoted scalar at `start` (which must be `'`); `''` is a literal quote and
/// backslashes are ordinary characters.
fn parse_single_quoted(chars: &[char], start: usize) -> Option<(String, usize)> {
    if chars.get(start) != Some(&'\'') {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < chars.len() {
        if chars[i] == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                out.push('\'');
                i += 2;
            } else {
                return Some((out, i + 1));
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    None
}

/// After a closing quote, only whitespace, or whitespace and then a comment, may follow. A `#`
/// that is not separated from the scalar by whitespace is not a comment, so the value is
/// malformed.
fn trailing_is_blank_or_comment(rest: &[char]) -> bool {
    let mut i = 0;
    while i < rest.len() && rest[i].is_whitespace() {
        i += 1;
    }
    if i == rest.len() {
        return true;
    }
    rest[i] == '#' && i > 0
}

/// The part of a plain scalar before an inline comment: a `#` at the start or after whitespace.
/// `#` elsewhere (a Windows path or file name such as `c:\notes\sharp#2.xlsx`) stays.
fn plain_before_comment(text: &str) -> &str {
    let mut previous_was_space = false;
    for (i, ch) in text.char_indices() {
        if ch == '#' && (i == 0 || previous_was_space) {
            return &text[..i];
        }
        previous_was_space = ch.is_whitespace();
    }
    text
}

/// Parse the value after `key:` or after a `-` sequence indicator. Returns `None` for an absent,
/// null or malformed value (unterminated quote, trailing junk, flow collection where a scalar is
/// expected). Plain scalars are trimmed and keep internal whitespace and `#` characters that do
/// not start a comment.
fn parse_value(raw: &str) -> Option<String> {
    let text = raw.trim_start();
    if text.is_empty() || text.starts_with('#') {
        return None;
    }
    if text.starts_with('"') || text.starts_with('\'') {
        let chars: Vec<char> = text.chars().collect();
        let (value, end) = parse_quoted(&chars, 0)?;
        if trailing_is_blank_or_comment(&chars[end..]) {
            return Some(value);
        }
        return None;
    }
    if text.starts_with('[') || text.starts_with('{') {
        return None;
    }
    let plain = plain_before_comment(text).trim_end();
    if plain.is_empty() { None } else { Some(plain.to_string()) }
}

fn is_sequence_item(content: &str) -> bool {
    sequence_item_rest(content).is_some()
}

fn push_sequence_item(memory: &mut Memory, favourite: bool, content: &str) {
    let Some(rest) = content.strip_prefix('-') else {
        return;
    };
    if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        return;
    }
    if let Some(value) = parse_value(rest) {
        if favourite {
            memory.favourite.push(value);
        } else {
            memory.history.push(value);
        }
    }
}

/// Parse the inline sequence form `[a, "b, c", 'd']`, returning the items in order. A comment or
/// an unterminated tail ends the list without losing the items already read.
fn parse_flow_sequence(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut items = Vec::new();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'[') {
        return items;
    }
    i += 1;
    loop {
        i = skip_ws(&chars, i);
        match chars.get(i) {
            None | Some(']') | Some('#') => break,
            Some(',') => {
                i += 1;
                continue;
            }
            Some('"') | Some('\'') => {
                let Some((value, end)) = parse_quoted(&chars, i) else {
                    break;
                };
                items.push(value);
                i = end;
            }
            Some(_) => {
                let start = i;
                let mut previous_was_space = false;
                let mut comment = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == ',' || ch == ']' {
                        break;
                    }
                    if ch == '#' && previous_was_space {
                        comment = true;
                        break;
                    }
                    previous_was_space = ch.is_whitespace();
                    i += 1;
                }
                let token: String = chars[start..i].iter().collect();
                let token = token.trim();
                if !token.is_empty() {
                    items.push(token.to_string());
                }
                if comment {
                    break;
                }
            }
        }
    }
    items
}

fn parse_flow_key(chars: &[char], start: usize) -> Option<(String, usize)> {
    if matches!(chars.get(start), Some('"') | Some('\'')) {
        let (key, end) = parse_quoted(chars, start)?;
        return Some((key, end));
    }
    let mut i = start;
    while i < chars.len() && !matches!(chars[i], ':' | ',' | '}' | '#') {
        i += 1;
    }
    if chars.get(i) != Some(&':') {
        return None;
    }
    let key: String = chars[start..i].iter().collect::<String>().trim().to_string();
    if key.is_empty() {
        return None;
    }
    Some((key, i))
}

/// Parse one flow-mapping or flow-sequence value starting at `start`, returning its scalar (or
/// `None` for an empty or non-scalar value) and where to continue. The value ends at a top-level
/// `,`, `}` or `]` or at a comment.
fn parse_flow_scalar(chars: &[char], start: usize) -> (Option<String>, usize) {
    let i = skip_ws(chars, start);
    let Some(&first) = chars.get(i) else {
        return (None, i);
    };
    if first == ',' || first == '}' || first == ']' || first == '#' {
        return (None, i);
    }
    if first == '"' || first == '\'' {
        return match parse_quoted(chars, i) {
            Some((value, end)) => (Some(value), end),
            None => (None, chars.len()),
        };
    }
    if first == '[' || first == '{' {
        return (None, skip_flow_entry(chars, i));
    }
    let mut end = i;
    let mut previous_was_space = false;
    while end < chars.len() {
        let ch = chars[end];
        if ch == ',' || ch == '}' || ch == ']' {
            break;
        }
        if ch == '#' && previous_was_space {
            break;
        }
        previous_was_space = ch.is_whitespace();
        end += 1;
    }
    let text: String = chars[i..end].iter().collect();
    let text = text.trim();
    if text.is_empty() { (None, end) } else { (Some(text.to_string()), end) }
}

/// Advance past one flow-mapping entry, to just after its comma or to its closing brace. Quotes
/// and nested flow collections are skipped over so their commas do not end the entry.
fn skip_flow_entry(chars: &[char], start: usize) -> usize {
    let mut i = skip_ws(chars, start);
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(open) = quote {
            if open == '"' && ch == '\\' {
                i += 2;
                continue;
            }
            if ch == open {
                quote = None;
            }
        } else {
            match ch {
                '"' | '\'' => quote = Some(ch),
                '[' | '{' => depth += 1,
                ']' | '}' if depth > 0 => depth -= 1,
                ',' if depth == 0 => return i + 1,
                '}' | ']' if depth == 0 => return i,
                _ => {}
            }
        }
        i += 1;
    }
    chars.len()
}

// ---------------------------------------------------------------------------
// YAML subset: rendering memory
// ---------------------------------------------------------------------------

/// Whether `value` can be written as a YAML plain scalar without changing what it means. Plain
/// Windows paths qualify (backslashes and `#` inside a name are safe); values with indicators,
/// comment or mapping markers, surrounding whitespace, control characters, or the spelling of a
/// YAML null/bool/number are quoted instead.
fn is_plain_scalar(value: &str) -> bool {
    if value.is_empty() || value.trim() != value {
        return false;
    }
    let Some(first) = value.chars().next() else {
        return false;
    };
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        return false;
    }
    let lowercase = value.to_ascii_lowercase();
    if matches!(lowercase.as_str(), "null" | "~" | "true" | "false" | ".nan" | ".inf" | "-.inf" | "+.inf") || value.parse::<f64>().is_ok() {
        return false;
    }
    let mut previous_was_space = false;
    for (index, ch) in value.char_indices() {
        if ch.is_control() || ch == '\u{2028}' || ch == '\u{2029}' || ch == '\u{feff}' {
            return false;
        }
        if ch == '#' && previous_was_space {
            return false;
        }
        if ch == ':' {
            let next = value[index + 1..].chars().next();
            if next.is_none_or(|next| next.is_whitespace()) {
                return false;
            }
        }
        previous_was_space = ch.is_whitespace();
    }
    true
}

/// Render `value` as a plain scalar when safe, otherwise as a double-quoted scalar with YAML
/// escapes. The output always parses back to exactly `value`.
fn yaml_scalar(value: &str) -> String {
    if is_plain_scalar(value) {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            ch if ch.is_control() || ch == '\u{2028}' || ch == '\u{2029}' => {
                let code = ch as u32;
                if code <= 0xFF {
                    out.push_str(&format!("\\x{code:02x}"));
                } else if code <= 0xFFFF {
                    out.push_str(&format!("\\u{code:04x}"));
                } else {
                    out.push_str(&format!("\\U{code:08x}"));
                }
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

// ---------------------------------------------------------------------------
// Row formatting
// ---------------------------------------------------------------------------

fn render_placeholder(inner: &str, stem: &str, extension: &str, name: &str, dir: &str) -> Option<String> {
    let (field, spec) = match inner.split_once(':') {
        Some((field, spec)) => (field, Some(spec)),
        None => (inner, None),
    };
    let value = match field {
        "fn" => stem,
        "e" => extension,
        "fne" => name,
        "dir" => dir,
        _ => return None,
    };
    let Some(spec) = spec else {
        return Some(value.to_string());
    };
    let (fill, align, width) = parse_format_spec(spec)?;
    Some(pad_value(value, fill, align, width))
}

fn is_alignment(ch: char) -> bool {
    matches!(ch, '<' | '>' | '^')
}

/// Parse `[fill]align[width]`, where the alignment is mandatory if a fill is given and the width
/// is optional. A width without an alignment left-aligns, as Python formats strings. Returns
/// `None` for any other spec, including one too wide to be a sane row.
fn parse_format_spec(spec: &str) -> Option<(char, char, usize)> {
    let chars: Vec<char> = spec.chars().collect();
    let mut fill = ' ';
    let mut align = '<';
    let mut rest = 0;
    if chars.len() >= 2 && is_alignment(chars[1]) {
        fill = chars[0];
        align = chars[1];
        rest = 2;
    } else if chars.first().is_some_and(|&ch| is_alignment(ch)) {
        align = chars[0];
        rest = 1;
    }
    let width: String = chars[rest..].iter().collect();
    if width.is_empty() {
        return Some((fill, align, 0));
    }
    if !width.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let width: usize = width.parse().ok()?;
    if width > MAX_PADDING {
        return None;
    }
    Some((fill, align, width))
}

/// Pad `value` to `width` characters with `fill`. A longer value is returned unchanged, and like
/// Python's `^` an odd amount of padding puts the extra character on the right.
fn pad_value(value: &str, fill: char, align: char, width: usize) -> String {
    let length = value.chars().count();
    let Some(padding) = width.checked_sub(length) else {
        return value.to_string();
    };
    let (left, right) = match align {
        '>' => (padding, 0),
        '^' => (padding / 2, padding - padding / 2),
        _ => (0, padding),
    };
    let mut out = String::with_capacity(value.len() + padding * fill.len_utf8());
    out.extend(std::iter::repeat_n(fill, left));
    out.push_str(value);
    out.extend(std::iter::repeat_n(fill, right));
    out
}

fn is_path_sep(ch: char) -> bool {
    ch == '/' || ch == '\\'
}

fn find_path_sep(path: &str, from: usize) -> Option<usize> {
    path.get(from..)?.find(is_path_sep).map(|offset| from + offset)
}

/// Byte length of the root prefix of `path`: a drive (`c:` or `c:\`), a UNC share root
/// (`\\server\share\`), a leading separator, or zero for a relative path. Used to tell a root's
/// separator apart from an ordinary trailing separator.
fn root_len(path: &str) -> usize {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return if bytes.len() >= 3 && is_path_sep(char::from(bytes[2])) { 3 } else { 2 };
    }
    if bytes.len() >= 2 && is_path_sep(char::from(bytes[0])) && is_path_sep(char::from(bytes[1])) {
        if let Some(server_end) = find_path_sep(path, 2)
            && server_end > 2
        {
            if let Some(share_end) = find_path_sep(path, server_end + 1) {
                return share_end + 1;
            }
            return path.len();
        }
        return 1;
    }
    if bytes.first().is_some_and(|byte| is_path_sep(char::from(*byte))) { 1 } else { 0 }
}

/// Split a path into its directory (in the original spelling) and file name. Trailing separators
/// are ignored like `std::path::Path` ignores them; a root keeps its separator; a bare file name
/// has an empty directory. Both Windows and POSIX separators are recognised on every target.
fn split_display_path(path: &str) -> (&str, &str) {
    if path.is_empty() {
        return ("", "");
    }
    let root = root_len(path);
    let bytes = path.as_bytes();
    let mut end = path.len();
    while end > root && is_path_sep(char::from(bytes[end - 1])) {
        end -= 1;
    }
    let trimmed = &path[..end];
    if end <= root {
        return (trimmed, "");
    }
    match trimmed.rfind(is_path_sep) {
        Some(separator) if separator >= root => {
            let raw = &trimmed[..separator];
            let stripped = raw.trim_end_matches(is_path_sep);
            let dir = if stripped.is_empty() { raw } else { stripped };
            (dir, &trimmed[separator + 1..])
        }
        _ => (&trimmed[..root], &trimmed[root..]),
    }
}

/// Split a file name into its stem and extension the way `std::path::Path` does: a leading dot
/// with no other dot (`.gitignore`) is part of the stem, a trailing dot (`foo.`) has an empty
/// extension, and `..`/`.` have none.
fn split_extension(name: &str) -> (&str, &str) {
    if name.is_empty() || name == "." || name == ".." {
        return (name, "");
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => (&name[..dot], &name[dot + 1..]),
        _ => (name, ""),
    }
}

// ---------------------------------------------------------------------------
// Path identity
// ---------------------------------------------------------------------------

/// The normalised key used when the path does not exist: separators become `/`, repeated
/// separators collapse, a trailing separator is dropped unless it is a root's, and on Windows
/// ASCII letters are lowercased. Cases are kept on other platforms.
fn normalized_path_key(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut previous_was_separator = false;
    for ch in path.chars() {
        if is_path_sep(ch) {
            if !previous_was_separator {
                out.push('/');
            }
            previous_was_separator = true;
        } else {
            out.push(ch);
            previous_was_separator = false;
        }
    }
    if out.ends_with('/') && out.len() > 1 && !is_drive_root(&out) {
        while out.len() > 1 && out.ends_with('/') {
            out.pop();
        }
    }
    if cfg!(windows) {
        out.make_ascii_lowercase();
    }
    out
}

fn is_drive_root(normalized: &str) -> bool {
    let bytes = normalized.as_bytes();
    bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/'
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The earlier one-line default: still accepted and split into the two lines.
    const LEGACY_ROW: &str = "{fne:<10} [{dir}]";

    fn formats(opened: RowFormat, history: RowFormat) -> Formats {
        Formats {
            opened,
            history,
            favourite: RowFormat::default(),
            warning_mdi: true,
            filespace: Filespace::default(),
            reload_hint: ReloadHint::default(),
            paths: Vec::new(),
            favourite_list: Vec::new(),
        }
    }

    #[test]
    fn default_rows_put_the_name_above_the_bracketed_directory() {
        let format = RowFormat::default();
        assert_eq!(format.lines(r"c:\abc\def\diag.xlsx"), ("diag.xlsx".to_string(), Some(r"  [c:\abc\def]".to_string())));
        // A bare relative file has no folder, so its directory line is left out.
        assert_eq!(format.lines("diag.xlsx"), ("diag.xlsx".to_string(), None));
        assert_eq!(
            format.lines(r"c:\abc\def\a-very-long-file-name.xlsx"),
            ("a-very-long-file-name.xlsx".to_string(), Some(r"  [c:\abc\def]".to_string()))
        );
        // The label joins the two visible lines; the directory template's two leading spaces stay.
        assert_eq!(format.label(r"c:\abc\def\diag.xlsx"), r"diag.xlsx   [c:\abc\def]");
    }

    #[test]
    fn name_and_dir_are_separate_templates_that_can_be_changed_or_left_out() {
        let custom = RowFormat::Lines { name: "{fn} ({e})".to_string(), dir: "in {dir}".to_string() };
        assert_eq!(custom.lines(r"c:\abc\def\diag.xlsx"), ("diag (xlsx)".to_string(), Some(r"in c:\abc\def".to_string())));
        assert_eq!(custom.label(r"c:\abc\def\diag.xlsx"), r"diag (xlsx) in c:\abc\def");
        // The name is trimmed, while the directory line keeps its template's leading whitespace
        // (and drops its trailing whitespace).
        let padded = RowFormat::Lines { name: "  {fne}  ".to_string(), dir: "    [{dir}]  ".to_string() };
        assert_eq!(padded.lines(r"c:\abc\def\diag.xlsx"), ("diag.xlsx".to_string(), Some(r"    [c:\abc\def]".to_string())));
        // An empty directory template leaves the row without a gray line.
        let name_only = RowFormat::Lines { name: "{fne}".to_string(), dir: String::new() };
        assert_eq!(name_only.lines(r"c:\abc\def\diag.xlsx"), ("diag.xlsx".to_string(), None));
        // A directory template around {dir}: no folder means no directory line, not empty brackets.
        assert_eq!(RowFormat::default().lines("diag.xlsx"), ("diag.xlsx".to_string(), None));
        // The same templates work for a POSIX path.
        assert_eq!(RowFormat::default().lines("/home/user/note.xlsx"), ("note.xlsx".to_string(), Some("  [/home/user]".to_string())));
    }

    #[test]
    fn split_entry_gives_the_name_line_and_the_bracketed_directory_line() {
        let (name, dir) = split_entry(LEGACY_ROW, r"c:\abc\def\diag.xlsx");
        assert_eq!(name, "diag.xlsx", "the padding before the directory is dropped from the name");
        assert_eq!(dir.as_deref(), Some(r"[c:\abc\def]"));
        // A bare relative file has no directory to put on a second line.
        assert_eq!(split_entry(LEGACY_ROW, "diag.xlsx"), ("diag.xlsx  []".to_string(), None));
        // A template without {dir} is one line.
        assert_eq!(split_entry("{fn}.{e}", r"c:\abc\diag.xlsx"), ("diag.xlsx".to_string(), None));
        // A template that writes both lines with a newline keeps them as lines.
        let (name, dir) = split_entry("{fne}\n  [{dir}]", r"c:\abc\def\diag.xlsx");
        assert_eq!((name.as_str(), dir.as_deref()), ("diag.xlsx", Some(r"[c:\abc\def]")));
        // A custom one-line format is split at the directory; the literal around it stays with its line.
        let (name, dir) = split_entry("OPEN {fn}.{e} @ {dir}", r"c:\abc\def\diag.xlsx");
        assert_eq!((name.as_str(), dir.as_deref()), ("OPEN diag.xlsx @", Some(r"c:\abc\def")));
        let (name, dir) = split_entry("[{dir}] {fne}", r"c:\abc\def\diag.xlsx");
        assert_eq!((name.as_str(), dir.as_deref()), ("diag.xlsx", Some(r"[c:\abc\def]")));
        // The name also contains the directory text: the split still follows the {dir} placeholder,
        // not the first occurrence of the text in the rendered row.
        let (name, dir) = split_entry(LEGACY_ROW, "abc/abc.xlsx");
        assert_eq!((name.as_str(), dir.as_deref()), ("abc.xlsx", Some("[abc]")));
        // Empty templates and paths never panic.
        assert_eq!(split_entry("", r"c:\a.xlsx"), (String::new(), None));
        assert_eq!(split_entry(LEGACY_ROW, ""), ("[]".to_string(), None));
        // A one-line row format splits the same way.
        assert_eq!(RowFormat::OneLine(LEGACY_ROW.to_string()).lines(r"c:\abc\def\diag.xlsx"), split_entry(LEGACY_ROW, r"c:\abc\def\diag.xlsx"));
    }

    #[test]
    fn placeholders_describe_windows_and_posix_paths() {
        let template = "{fn}|{e}|{fne}|{dir}";
        assert_eq!(format_entry(template, r"c:\abc\def\diag.xlsx"), r"diag|xlsx|diag.xlsx|c:\abc\def");
        assert_eq!(format_entry(template, "C:/abc/def/Report.v2.xlsx"), "Report.v2|xlsx|Report.v2.xlsx|C:/abc/def");
        assert_eq!(format_entry(template, "/home/user/note.xlsx"), "note|xlsx|note.xlsx|/home/user");
        assert_eq!(format_entry(template, "sub/dir/note.xlsx"), "note|xlsx|note.xlsx|sub/dir");
        assert_eq!(format_entry(template, r"sub\dir\file"), r"file||file|sub\dir");
        assert_eq!(format_entry(template, "note.xlsx"), "note|xlsx|note.xlsx|");
        assert_eq!(format_entry(template, "archive.tar.gz"), "archive.tar|gz|archive.tar.gz|");
        assert_eq!(format_entry(template, "🦀/文件.表"), "文件|表|文件.表|🦀");
    }

    #[test]
    fn roots_keep_their_separator() {
        let template = "{dir}|{fn}|{fne}";
        assert_eq!(format_entry(template, "/note.xlsx"), "/|note|note.xlsx");
        assert_eq!(format_entry(template, r"c:\note.xlsx"), r"c:\|note|note.xlsx");
        assert_eq!(format_entry(template, "C:/note.xlsx"), "C:/|note|note.xlsx");
        assert_eq!(format_entry(template, r"\\server\share\note.xlsx"), r"\\server\share\|note|note.xlsx");
        assert_eq!(format_entry(template, r"\\server\share\dir\note.xlsx"), r"\\server\share\dir|note|note.xlsx");
        assert_eq!(format_entry(template, "/"), "/||");
        assert_eq!(format_entry(template, r"c:\"), r"c:\||");
    }

    #[test]
    fn alignment_pads_by_characters_and_never_truncates() {
        assert_eq!(format_entry("{fn:<6}", "ab.xlsx"), "ab    ");
        assert_eq!(format_entry("{fn:>6}", "ab.xlsx"), "    ab");
        assert_eq!(format_entry("{fn:^6}", "ab.xlsx"), "  ab  ");
        assert_eq!(format_entry("{fn:^7}", "ab.xlsx"), "  ab   ");
        assert_eq!(format_entry("{fn:*<6}", "ab.xlsx"), "ab****");
        assert_eq!(format_entry("{fn:*>6}", "ab.xlsx"), "****ab");
        assert_eq!(format_entry("{fn:0^5}", "ab.xlsx"), "0ab00");
        assert_eq!(format_entry("{fn:<4}", "abcdef.xlsx"), "abcdef");
        assert_eq!(format_entry("{fn:5}", "ab.xlsx"), "ab   ");
        // Widths count characters, not UTF-8 bytes: "文件" is two characters and six bytes.
        assert_eq!(format_entry("{fn:>4}", "文件.xlsx"), "  文件");
        assert_eq!(format_entry("{fn:^5}", "文件.xlsx"), " 文件  ");
        assert_eq!(format_entry("{fn:*>4}", "文件.xlsx"), "**文件");
    }

    #[test]
    fn escaped_braces_are_literal_and_unknown_placeholders_stay_literal() {
        assert_eq!(format_entry("{{fne}}", "c:/a/diag.xlsx"), "{fne}");
        assert_eq!(format_entry("{{{fne}}}", "c:/a/diag.xlsx"), "{diag.xlsx}");
        assert_eq!(format_entry("{unknown} {fn}", "c:/a/diag.xlsx"), "{unknown} diag");
        assert_eq!(format_entry("{unknown:>10} [{dir}]", "c:/a/diag.xlsx"), "{unknown:>10} [c:/a]");
        assert_eq!(format_entry("{fne:<10} [{dir}]", "c:/a/diag.xlsx"), "diag.xlsx  [c:/a]");
        // Specs the formatter does not understand leave the placeholder visible rather than guessing.
        assert_eq!(format_entry("{fne:.3} {fn}", "c:/a/diag.xlsx"), "{fne:.3} diag");
        assert_eq!(format_entry("{fne:<}", "c:/a/diag.xlsx"), "diag.xlsx");
        assert_eq!(format_entry("{fne:}", "c:/a/diag.xlsx"), "diag.xlsx");
        assert_eq!(format_entry("{fne", "c:/a/diag.xlsx"), "{fne");
        assert_eq!(format_entry("fne}", "c:/a/diag.xlsx"), "fne}");
        assert_eq!(format_entry("", "c:/a/diag.xlsx"), "");
    }

    #[test]
    fn dotfile_names_follow_path_semantics() {
        let template = "{fn}|{e}|{fne}|{dir}";
        assert_eq!(format_entry(template, "a/foo."), "foo||foo.|a");
        assert_eq!(format_entry(template, "a/..foo"), ".|foo|..foo|a");
        assert_eq!(format_entry(template, "a/foo.."), "foo.||foo..|a");
        assert_eq!(format_entry(template, "a/.env.local"), ".env|local|.env.local|a");
        assert_eq!(format_entry(template, "a/.gitignore"), ".gitignore||.gitignore|a");
    }

    #[test]
    fn hostile_templates_and_paths_do_not_panic() {
        let templates = [
            "",
            "{",
            "}",
            "{{",
            "}}",
            "{fne",
            "{fne:<",
            "{fne:}",
            "{fne:.3}",
            "{fne:<99999999999999999999999999}",
            "{fne:<99999999}",
            "{}",
            "{:}",
            "{fne:🦀>5}",
            "{fne:{width}}",
            "{dir:^}",
            "{{{fne}}}}",
        ];
        let paths = [
            "",
            "/",
            "\\",
            "c:",
            r"c:\",
            "a//b///",
            "./x.",
            "...",
            "a b/.x",
            "🦀/文件.表",
            r"c:\a\b.\",
            "a/foo.",
            "..",
            ".",
            "//server/share",
            "c:\\a\\b\nc.xlsx",
        ];
        for template in templates {
            for path in paths {
                let rendered = format_entry(template, path);
                assert!(rendered.len() < 100_000, "{template:?} on {path:?} produced {} bytes", rendered.len());
            }
        }
        // A width too large to be reasonable is treated as a malformed spec.
        assert_eq!(format_entry("{fne:<99999999}", "c:/a/diag.xlsx"), "{fne:<99999999}");
    }

    #[test]
    fn settings_read_display_flags_and_the_two_line_row_formats() {
        // The shape a user edits: display.warning-mdi false and opened/history each with name and dir.
        let text = r#"
local:
  display:
    warning-mdi: false # 不要显示上面的警告框了
  opened:
    name: "{fne}"     # diag.xlsx
    dir:  "  [{dir}]" #  [c:\abc], {fn}表示文件名,{e}表示拓展名,{fne}表示文件名.ext,{dir}表示文件目录
  history:
    name: "{fne}"
    dir:  "  [{dir}]"
"#;
        assert_eq!(parse_settings(text), Formats { warning_mdi: false, ..Formats::default() });
        // A name and a dir template of their own; a missing dir keeps the default and an empty
        // dir leaves the gray line out.
        let custom = "local:\n  opened:\n    name: \"> {fn}\"\n    dir: \"<{dir}>\"\n  history:\n    name: '<{e}>'\n    dir: \"\"\n";
        assert_eq!(
            parse_settings(custom),
            formats(
                RowFormat::Lines { name: "> {fn}".to_string(), dir: "<{dir}>".to_string() },
                RowFormat::Lines { name: "<{e}>".to_string(), dir: String::new() }
            )
        );
        let only_name = "local:\n  opened:\n    name: \"{fn}.{e}\"\n";
        assert_eq!(parse_settings(only_name).opened, RowFormat::Lines { name: "{fn}.{e}".to_string(), dir: DEFAULT_DIR_FORMAT.to_string() });
        assert!(parse_settings(only_name).warning_mdi, "showing the warning box is the default");
    }

    #[test]
    fn the_warning_mdi_flag_is_read_from_display() {
        for (raw, want) in [
            ("false", false),
            ("true", true),
            ("FALSE", false),
            ("no", false),
            ("yes", true),
            ("off", false),
            ("on", true),
            ("0", false),
            ("1", true),
        ] {
            let text = format!("local:\n  display:\n    warning-mdi: {raw}\n");
            assert_eq!(parse_settings(&text).warning_mdi, want, "{raw}");
        }
        // Unknown spellings keep the default; an unknown value does not break the row formats.
        let text = "local:\n  display:\n    warning-mdi: maybe\n  opened:\n    name: \"{fn}\"\n";
        let parsed = parse_settings(text);
        assert!(parsed.warning_mdi);
        assert_eq!(parsed.opened, RowFormat::Lines { name: "{fn}".to_string(), dir: DEFAULT_DIR_FORMAT.to_string() });
    }

    #[test]
    fn filespace_dock_and_hidetime_are_read_from_display() {
        // The user's shape: the file area docked on the right and auto-hidden after 5 seconds.
        let text = r#"
local:
  display:
    filespace:
      dock: right # 已打开的文件这个工作区放右边
      hidetime: 5 # 5s后自动收起工作区,0表示不自动收起, 移动到文件区自动展开
    warning-mdi: false
"#;
        let parsed = parse_settings(text);
        assert_eq!(parsed.filespace, Filespace { dock: Dock::Right, hide_after_ms: 5000, ..Filespace::default() });
        assert!(!parsed.warning_mdi);
        assert_eq!(parsed.opened, RowFormat::default(), "an unknown section beside the filespace keeps the row defaults");

        // Defaults: left, no auto-hide. `hidetime: 0` never hides; fractions and another case work.
        assert_eq!(parse_settings("local:\n  display:\n    filespace:\n      dock: left\n").filespace, Filespace::default());
        assert_eq!(
            parse_settings("local:\n  display:\n    filespace:\n      dock: RIGHT\n      hidetime: 0\n").filespace,
            Filespace { dock: Dock::Right, hide_after_ms: 0, ..Filespace::default() }
        );
        assert_eq!(parse_settings("local:\n  display:\n    filespace:\n      hidetime: 0.4\n").filespace.hide_after_ms, 400);
        assert_eq!(
            parse_settings("local:\n  display:\n    filespace:\n      hidetime: 99999\n").filespace.hide_after_ms,
            (MAX_HIDE_SECONDS * 1000.0) as u64,
            "an over-long delay is clamped to an hour"
        );

        // Bad values keep each key's own default without breaking the rest of the settings.
        let bad = parse_settings("local:\n  display:\n    filespace:\n      dock: sideways\n      hidetime: soon\n    warning-mdi: false\n");
        assert_eq!(bad.filespace, Filespace::default());
        assert!(!bad.warning_mdi);
        assert_eq!(
            parse_settings("local:\n  display:\n    filespace:\n      hidetime: -5\n").filespace.hide_after_ms,
            0,
            "a negative delay never auto-hides"
        );
        assert_eq!(parse_settings("local:\n  display:\n    filespace:\n      hidetime: NaN\n").filespace.hide_after_ms, 0);
        // Flow mappings, nested in the display block and inline.
        let flow = parse_settings("local: {display: {filespace: {dock: right, hidetime: 2.5}, warning-mdi: false}}");
        assert_eq!(flow.filespace, Filespace { dock: Dock::Right, hide_after_ms: 2500, ..Filespace::default() });
        assert!(!flow.warning_mdi);
        let block_flow = parse_settings("local:\n  display:\n    filespace: {dock: right, hidetime: 3}\n");
        assert_eq!(block_flow.filespace, Filespace { dock: Dock::Right, hide_after_ms: 3000, ..Filespace::default() });
    }

    #[test]
    fn earlier_one_line_formats_are_still_read_and_split() {
        let text = r#"
local:
  opened:  "{fne:<10} [{dir}]" # 表示diag.xlsx [c:\abc], {fn}表示文件名,{e}表示拓展名,{fne}表示文件名.ext,{dir}表示文件目录
  history: "{fne:<10} [{dir}]" # 表示diag.xlsx [c:\abc], {fn}表示文件名,{e}表示拓展名,{fne}表示文件名.ext,{dir}表示文件目录
"#;
        let parsed = parse_settings(text);
        assert_eq!(parsed.opened, RowFormat::OneLine(LEGACY_ROW.to_string()));
        assert_eq!(parsed.history, RowFormat::OneLine(LEGACY_ROW.to_string()));
        // The earlier one-line form still splits into the name and bracketed directory, dropping
        // the whitespace around the join (the two-line default keeps its template's indentation).
        let (name, dir) = parsed.opened.lines(r"c:\abc\def\diag.xlsx");
        assert_eq!(name, "diag.xlsx");
        assert_eq!(dir.as_deref(), Some(r"[c:\abc\def]"));
        let custom = "local:\n  opened: '> {fne}' # open\n  history: \"<{fn}>\\t{dir}\" # hist\n";
        assert_eq!(parse_settings(custom), formats(RowFormat::OneLine("> {fne}".to_string()), RowFormat::OneLine("<{fn}>\t{dir}".to_string())));
        // Switching one row to the name/dir mapping leaves the other on its one-line format.
        let mixed = "local:\n  opened:\n    name: \"{fn}\"\n    dir: \"[{dir}]\"\n  history: \"<{fne}>\"\n";
        let parsed = parse_settings(mixed);
        assert_eq!(parsed.opened.lines("c:/a/diag.xlsx"), ("diag".to_string(), Some("[c:/a]".to_string())));
        assert_eq!(parsed.history.lines("c:/a/diag.xlsx"), ("<diag.xlsx>".to_string(), None));
    }

    #[test]
    fn settings_handle_comments_quotes_and_unquoted_scalars() {
        let text = "local:\n  opened: c:\\a#b\\{fne}  # trailing comment\n  history: 'it''s # {fne}'\n";
        assert_eq!(parse_settings(text), formats(RowFormat::OneLine(r"c:\a#b\{fne}".to_string()), RowFormat::OneLine("it's # {fne}".to_string())));
        let crlf = "local:\r\n\r\n  # comment\r\n  opened: \"<{fn}>\"\r\n  history: \"<{dir}>\"\r\n";
        assert_eq!(parse_settings(crlf), formats(RowFormat::OneLine("<{fn}>".to_string()), RowFormat::OneLine("<{dir}>".to_string())));
        let bom = "\u{feff}local:\n  opened: \"bom\"\n";
        assert_eq!(parse_settings(bom).opened, RowFormat::OneLine("bom".to_string()));
        // Unquoted values inside the nested mapping keep a `#` that is not a comment.
        let nested = "local:\n  opened:\n    name: c:\\a#b\\{fne}  # trailing comment\n    dir: x # note\n";
        assert_eq!(parse_settings(nested).opened, RowFormat::Lines { name: r"c:\a#b\{fne}".to_string(), dir: "x".to_string() });
    }

    #[test]
    fn quoted_settings_preserve_escapes_and_spaces_exactly() {
        let text = r#"local:
  opened:
    name: "  {fne}  "
    dir: "quote \" {dir} \\ {fn} \u4e2d"
"#;
        let formats = parse_settings(text);
        assert_eq!(formats.opened, RowFormat::Lines { name: "  {fne}  ".to_string(), dir: "quote \" {dir} \\ {fn} 中".to_string() });
        // The row trims the padding around a line; the escapes arrive intact.
        assert_eq!(formats.opened.lines("c:/a/diag.xlsx"), ("diag.xlsx".to_string(), Some("quote \" c:/a \\ diag 中".to_string())));
    }

    #[test]
    fn malformed_settings_fall_back_field_by_field() {
        let text = "local:\n  opened: \"unterminated\n  history: \"only history\"\n";
        assert_eq!(parse_settings(text), formats(RowFormat::default(), RowFormat::OneLine("only history".to_string())));
        let junk = "local:\n  opened: \"x\" junk\n  history: ok\n";
        assert_eq!(parse_settings(junk), formats(RowFormat::default(), RowFormat::OneLine("ok".to_string())));
        let lists = "local:\n  opened: [a, b]\n  history: {x: y}\n";
        assert_eq!(parse_settings(lists), Formats::default());
        // An explicitly quoted empty string is a valid format, not a missing field.
        let empty = "local:\n  opened: \"\"\n  history: \"\"\n";
        assert_eq!(parse_settings(empty), formats(RowFormat::OneLine(String::new()), RowFormat::OneLine(String::new())));
        assert_eq!(parse_settings(empty).opened.lines("c:/a/diag.xlsx"), (String::new(), None));
        // A malformed name keeps the default name; a valid dir beside it is still read.
        let partial = "local:\n  opened:\n    name: \"unterminated\n    dir: \"<{dir}>\"\n  display:\n    warning-mdi: nope\n";
        let parsed = parse_settings(partial);
        assert_eq!(parsed.opened, RowFormat::Lines { name: DEFAULT_NAME_FORMAT.to_string(), dir: "<{dir}>".to_string() });
        assert!(parsed.warning_mdi);
        // A dir the user wrote as an empty string hides the line even when {dir} is present.
        let hidden = "local:\n  opened:\n    name: \"{fne}\"\n    dir: \"\"\n";
        assert_eq!(parse_settings(hidden).opened.lines("c:/a/diag.xlsx"), ("diag.xlsx".to_string(), None));
    }

    #[test]
    fn settings_ignore_unknown_sections_and_nested_keys() {
        let text = r#"other:
  opened: "nope"
local:
  opened: "yes"
  unknown: x
  nested:
    history: "no"
  history: "[hist]"
other:
  opened: "also nope"
"#;
        assert_eq!(parse_settings(text), formats(RowFormat::OneLine("yes".to_string()), RowFormat::OneLine("[hist]".to_string())));
        let nested_first = "local:\n  opened:\n    nested: \"no\"\n  history: \"real\"\n";
        assert_eq!(parse_settings(nested_first), formats(RowFormat::default(), RowFormat::OneLine("real".to_string())));
        // An unknown key inside display or a row mapping is ignored; its children do not become settings.
        let unknown = "local:\n  display:\n    warning-mdi: false\n    other:\n      warning-mdi: true\n  opened:\n    name: \"{fn}\"\n    unknown:\n      dir: \"no\"\n  history:\n    dir: \"[{dir}]\"\n";
        let parsed = parse_settings(unknown);
        assert!(!parsed.warning_mdi);
        assert_eq!(parsed.opened, RowFormat::Lines { name: "{fn}".to_string(), dir: DEFAULT_DIR_FORMAT.to_string() });
        assert_eq!(parsed.history, RowFormat::Lines { name: DEFAULT_NAME_FORMAT.to_string(), dir: "[{dir}]".to_string() });
    }

    #[test]
    fn settings_accept_flow_mappings() {
        let text = r#"local: {opened: "A {fne}", history: 'B {dir}'} # comment"#;
        assert_eq!(parse_settings(text), formats(RowFormat::OneLine("A {fne}".to_string()), RowFormat::OneLine("B {dir}".to_string())));
        let quoted = r#"local: { "opened": "first, second", history: plain }"#;
        assert_eq!(parse_settings(quoted), formats(RowFormat::OneLine("first, second".to_string()), RowFormat::OneLine("plain".to_string())));
        let nested = r#"local: {display: {warning-mdi: false}, opened: {name: "{fn}", dir: "[{dir}]"}, history: {name: "{fne}", dir: ""}}"#;
        assert_eq!(
            parse_settings(nested),
            Formats {
                opened: RowFormat::Lines { name: "{fn}".to_string(), dir: "[{dir}]".to_string() },
                history: RowFormat::Lines { name: "{fne}".to_string(), dir: String::new() },
                favourite: RowFormat::default(),
                warning_mdi: false,
                filespace: Filespace::default(),
                ..Formats::default()
            }
        );
        let section_flow = "local:\n  opened: {name: \"{fn}\", dir: \"<{dir}>\"}\n  display: {warning-mdi: false}\n";
        let parsed = parse_settings(section_flow);
        assert_eq!(parsed.opened, RowFormat::Lines { name: "{fn}".to_string(), dir: "<{dir}>".to_string() });
        assert!(!parsed.warning_mdi);
        // A flow sequence is not a row format: `opened` keeps its default and the keys that
        // follow are still read.
        let seq = r#"local: {opened: [a, b], history: "B {dir}", display: {warning-mdi: false}}"#;
        let parsed = parse_settings(seq);
        assert_eq!(parsed.opened, RowFormat::default());
        assert_eq!(parsed.history, RowFormat::OneLine("B {dir}".to_string()));
        assert!(!parsed.warning_mdi);
    }

    #[test]
    fn hostile_settings_input_never_panics() {
        let inputs = [
            "",
            "local",
            "local:",
            "local: {",
            "local:\n  opened:",
            "local:\n  opened: \"bad",
            "local:\n  opened: [a]\n  history: '{fne}'",
            "local:\n  opened: \"x\" junk\n  history: ok",
            "local: [a, b]",
            "local: {opened: \"bad",
            "local: {opened: [a], history: {b: c}}",
            "local:\n  opened: 1\n  history: true",
            "\u{feff}local:\n  opened: \"bom\"\n",
            ":::\n  opened: x",
            "local:\n  display:\n",
            "local:\n  display:\n    warning-mdi:",
            "local:\n  display:\n    warning-mdi: [a, b]\n",
            "local:\n  opened:\n    name:\n    dir:\n  history:\n    name: \"bad\n",
            "local: {opened: {name: \"{fne}\", dir: {x: y}}, display: {warning-mdi: false}",
            "local:\n\topened:\n\t\tname: \"{fne}\"\n\t\tdir: \"[{dir}]\"\n",
            "local:\n  opened:\n      name: \"deep\"\n    dir: \"odd\"\n",
            "local:\n  - a\n  - b\n",
            "reload-hint: [[1], [2]]\n",
            "reload-hint:\n  - 1\n  - {a: b}\n",
            "local:\n  display:\n    filespace:\n      margin:\n        - 1\n        - x\n",
            "local:\n  favourite:\n    list:\n      - [nested]\n      - { file: \"bad\n",
            "local: {path: [a, b], favourite: {list: {file: x}}}\n",
        ];
        for text in inputs {
            let parsed = parse_settings(text);
            let _ = parsed.opened.lines("c:/a/diag.xlsx");
            let _ = parsed.history.lines("c:/a/diag.xlsx");
            let _ = parsed.warning_mdi;
        }
        assert_eq!(
            parse_settings("local:\n  opened: 1\n  history: true\n"),
            formats(RowFormat::OneLine("1".to_string()), RowFormat::OneLine("true".to_string()))
        );
    }

    #[test]
    fn default_settings_yaml_starts_with_local_and_roundtrips() {
        let yaml = default_settings_yaml();
        let sample = r#"local:
  display:
    filespace:
      dock: left # 已打开的文件这个工作区放左边或右边（left | right）
      hidetime: 0 # 秒；大于 0 时，鼠标离开文件区这么久后自动收起，移到文件区自动展开（0 不自动收起）
      margin: [0, 0, 0, 0] # 每个列表项四周的间距（逻辑像素）：[上, 右, 下, 左]；也可写 1 个或 2 个值
    warning-mdi: true # 设为 false 时不显示打开文件时的警告框（警告仍显示在顶部提示条）
  opened:
    name: "{fne}" # diag.xlsx
    dir:  "  [{dir}]" # diag.xlsx  [c:\abc], {fn}表示文件名,{e}表示拓展名,{fne}表示文件名.ext,{dir}表示文件目录
  history:
    name: "{fne}"
    dir:  "  [{dir}]"
"#;
        assert!(yaml.starts_with(sample), "{yaml}");
        for placeholder in ["{fn}", "{e}", "{fne}", "{dir}"] {
            assert!(yaml.contains(placeholder), "{yaml}");
        }
        assert_eq!(parse_settings(&yaml), Formats::default());
        assert_eq!(parse_settings(&yaml).filespace, Filespace::default(), "the default docks left and never auto-hides");
        assert_eq!(parse_settings(&yaml.replace("hidetime: 0", "hidetime: 5")).filespace.hide_after_ms, 5000);
        assert_eq!(parse_settings(&yaml.replace("dock: left", "dock: right")).filespace.dock, Dock::Right);
        assert_eq!(yaml.lines().filter(|line| line.starts_with("    name:")).count(), 3);
        assert_eq!(yaml.lines().filter(|line| line.starts_with("    dir:")).count(), 3);
        assert!(yaml.contains("# Placeholders:"), "{yaml}");
        // The favourite rows keep their own name/dir templates in setting.yaml; the list and the
        // path map are shown as commented examples, so the defaults read back as empty.
        assert!(yaml.contains("  favourite:\n    name: \"{fne}\"\n    dir:  \"  [{dir}]\"\n"), "{yaml}");
        assert!(yaml.contains("#   list:\n"), "{yaml}");
        assert!(yaml.contains("# local.path names the folders used by {path.<name>}"), "{yaml}");
        assert!(yaml.contains("reload-hint: [100, 400, 3]\n"), "{yaml}");
        assert_eq!(
            parse_settings(&yaml.replace("reload-hint: [100, 400, 3]", "reload-hint: [50, 250, 2]")).reload_hint,
            ReloadHint { on_ms: 50, off_ms: 250, count: 2 }
        );
        assert_eq!(
            parse_settings(&yaml.replace("margin: [0, 0, 0, 0]", "margin: [1, 0, 1, 0]")).filespace.margin,
            RowMargin { top: 1, right: 0, bottom: 1, left: 0 }
        );
        let fav = parse_settings("local:\n  favourite:\n    name: \"{fn}\"\n    dir: \"<{dir}>\"\n");
        assert_eq!(fav.favourite, RowFormat::Lines { name: "{fn}".to_string(), dir: "<{dir}>".to_string() });
        // The documentation's example with the warning box turned off reads back as written.
        let hidden = yaml.replace("warning-mdi: true", "warning-mdi: false");
        assert!(!parse_settings(&hidden).warning_mdi);
    }

    #[test]
    fn memory_parses_block_and_inline_lists_in_file_order() {
        let block = r#"history:
  - c:\abc\def\note.xlsx
  - "c:\\abc\\def\\note 2.xlsx" # second
  - 'c:\it''s\note3.xlsx'
"#;
        assert_eq!(
            parse_memory(block),
            Memory {
                history: vec![r"c:\abc\def\note.xlsx".to_string(), r"c:\abc\def\note 2.xlsx".to_string(), r"c:\it's\note3.xlsx".to_string()],
                ..Memory::default()
            }
        );
        let inline = r#"history: [c:\a.xlsx, "c:\\b c.xlsx", d#e.xlsx] # comment"#;
        assert_eq!(parse_memory(inline).history, vec![r"c:\a.xlsx".to_string(), r"c:\b c.xlsx".to_string(), "d#e.xlsx".to_string()]);
        assert_eq!(parse_memory("history: []\n"), Memory::default());
        let indentless = "history:\n- c:\\a.xlsx\n- c:\\b.xlsx\n";
        assert_eq!(parse_memory(indentless).history, vec![r"c:\a.xlsx".to_string(), r"c:\b.xlsx".to_string()]);
    }

    #[test]
    fn memory_reads_favourites_in_order_and_the_remembered_filespace_width() {
        let text = r#"history:
  - c:\a.xlsx
favourite:
  - c:\pinned\one.xlsx
  - c:\pinned\two.xlsx
  - "c:\\pinned\\spaced name.xlsx"
filespace:
  width: 360
"#;
        let m = parse_memory(text);
        assert_eq!(m.history, vec![r"c:\a.xlsx".to_string()]);
        assert_eq!(
            m.favourite,
            vec![r"c:\pinned\one.xlsx".to_string(), r"c:\pinned\two.xlsx".to_string(), r"c:\pinned\spaced name.xlsx".to_string()]
        );
        assert_eq!(m.filespace_width, Some(360));

        // Inline forms; a missing, nonsense or non-positive width keeps the default.
        let inline = "history: []\nfavourite: [d:\\x.xlsx, 'e:\\y z.xlsx']\nfilespace: {width: 420}\n";
        let m = parse_memory(inline);
        assert_eq!(m.favourite, vec![r"d:\x.xlsx".to_string(), r"e:\y z.xlsx".to_string()]);
        assert_eq!(m.filespace_width, Some(420));
        assert_eq!(parse_memory("filespace:\n  width: soon\n").filespace_width, None);
        assert_eq!(parse_memory("filespace:\n  width: -5\n").filespace_width, None);
        assert_eq!(parse_memory("filespace:\n  width: 0\n").filespace_width, None);
        assert_eq!(parse_memory("filespace:\n  width: 99999\n").filespace_width, Some(8000), "stored widths are clamped");
        // The sections can come in any order and end at the next top-level key.
        let order = "filespace:\n  width: 300\nfavourite:\n  - c:\\pin.xlsx\nhistory:\n  - c:\\h.xlsx\n";
        let m = parse_memory(order);
        assert_eq!(m.filespace_width, Some(300));
        assert_eq!(m.favourite, vec![r"c:\pin.xlsx".to_string()]);
        assert_eq!(m.history, vec![r"c:\h.xlsx".to_string()]);
        // A favourite row that happens to contain `filespace:` text stays a path.
        let tricky = "favourite:\n  - c:\\notes\\filespace: width.xlsx\n";
        assert_eq!(parse_memory(tricky).favourite, vec![r"c:\notes\filespace: width.xlsx".to_string()]);
    }

    #[test]
    fn memory_render_roundtrips_favourites_and_width_and_history_keeps_five() {
        let memory = Memory {
            history: (0..8).map(|i| format!(r"c:\h\note{i}.xlsx")).collect(),
            favourite: vec![r"c:\pin\b.xlsx".to_string(), r"c:\pin\a #1.xlsx".to_string()],
            filespace_width: Some(355),
        };
        // Rendering writes the two lists and the width; reading it back keeps the favourite order
        // and the width, and only the newest MAX_HISTORY (five) history entries.
        let rendered = render_memory(&memory);
        assert!(rendered.contains("favourite:\n  - c:\\pin\\b.xlsx\n  - \"c:\\\\pin\\\\a #1.xlsx\"\n"), "{rendered}");
        assert!(rendered.ends_with("filespace:\n  width: 355\n"), "{rendered}");
        let back = parse_memory(&rendered);
        assert_eq!(back.favourite, memory.favourite);
        assert_eq!(back.filespace_width, Some(355));
        assert_eq!(MAX_HISTORY, 5);
        assert_eq!(back.history.len(), 5);
        assert_eq!(back.history[0], r"c:\h\note0.xlsx");
        assert_eq!(back.history[4], r"c:\h\note4.xlsx");
        // No favourites and no width leaves the old history-only document.
        assert_eq!(render_memory(&Memory { history: vec![r"c:\a.xlsx".to_string()], ..Memory::default() }), "history:\n  - c:\\a.xlsx\n");
        assert_eq!(render_memory(&Memory::default()), "history: []\n");
        assert_eq!(
            render_memory(&Memory { history: vec![], favourite: vec![r"c:\p.xlsx".to_string()], filespace_width: None }),
            "history: []\nfavourite:\n  - c:\\p.xlsx\n"
        );
        assert_eq!(parse_memory(&render_memory(&Memory::default())), Memory::default());
    }

    #[test]
    fn remember_favourite_appends_dedupes_and_forget_removes() {
        let a = r"c:\pin-test\a.xlsx".to_string();
        let b = r"c:\pin-test\b.xlsx".to_string();
        let c = r"c:\pin-test\c.xlsx".to_string();
        let mut fav = vec![a.clone()];
        assert!(remember_favourite(&mut fav, &b), "a new favourite goes at the end");
        assert_eq!(fav, vec![a.clone(), b.clone()]);
        assert!(!remember_favourite(&mut fav, r"c:/pin-test/B.xlsx"), "a different spelling of the same path is already a favourite");
        assert_eq!(fav.len(), 2);
        assert!(!remember_favourite(&mut fav, ""), "an empty path is not a file");
        assert!(remember_favourite(&mut fav, &c));
        assert_eq!(fav, vec![a.clone(), b.clone(), c.clone()], "new favourites append at the end, in order");
        assert!(forget_favourite(&mut fav, r"C:\PIN-TEST\B.XLSX"), "forgetting uses the same path key");
        assert_eq!(fav, vec![a.clone(), c.clone()]);
        assert!(!forget_favourite(&mut fav, &b), "nothing to forget reports false");
        let mut full: Vec<String> = (0..MAX_FAVOURITE).map(|i| format!(r"c:\pin-test\many{i}.xlsx")).collect();
        assert!(!remember_favourite(&mut full, r"c:\pin-test\overflow.xlsx"), "the list stops at MAX_FAVOURITE");
        assert_eq!(full.len(), MAX_FAVOURITE);
    }

    #[test]
    fn memory_decodes_double_quoted_escapes() {
        let text = r#"history:
  - "tab\there.xlsx"
  - "line\nbreak.xlsx"
  - "quote\"and\\slash.xlsx"
  - "\u4e2d\u6587.xlsx"
  - "\uD83E\uDD80crab.xlsx"
"#;
        assert_eq!(
            parse_memory(text).history,
            vec![
                "tab\there.xlsx".to_string(),
                "line\nbreak.xlsx".to_string(),
                "quote\"and\\slash.xlsx".to_string(),
                "中文.xlsx".to_string(),
                "🦀crab.xlsx".to_string(),
            ]
        );
        let flow = "history: [a, 'b''c', \"d\\\"e\"]\n";
        assert_eq!(parse_memory(flow).history, vec!["a".to_string(), "b'c".to_string(), "d\"e".to_string()]);
    }

    #[test]
    fn memory_comments_do_not_swallow_hashes_inside_paths() {
        let text = r#"history:
  - c:\notes\#1 report.xlsx # the first
  - c:\notes\sharp#2.xlsx
  - "c:\\notes\\trail #3.xlsx" # quoted hash
  - 'c:\notes\trail #4.xlsx' # single-quoted hash
"#;
        assert_eq!(
            parse_memory(text).history,
            vec![
                r"c:\notes\#1 report.xlsx".to_string(),
                r"c:\notes\sharp#2.xlsx".to_string(),
                r"c:\notes\trail #3.xlsx".to_string(),
                r"c:\notes\trail #4.xlsx".to_string(),
            ]
        );
    }

    #[test]
    fn memory_ignores_unknown_sections_and_tolerates_malformed_input() {
        let text = r#"other:
  - ignored.xlsx
history:
  # a comment
  - c:\keep.xlsx
  - "also # kept.xlsx" # trailing
  - 'c:\it''s.xlsx'
other:
  - ignored2.xlsx
"#;
        assert_eq!(parse_memory(text).history, vec![r"c:\keep.xlsx".to_string(), "also # kept.xlsx".to_string(), r"c:\it's.xlsx".to_string()]);
        assert_eq!(parse_memory("history: [a,,b,]").history, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(parse_memory("history: [").history, Vec::<String>::new());
        assert_eq!(parse_memory("history: [a # comment").history, vec!["a".to_string()]);
        let damaged = "history:\n  -\n  - c:\\ok.xlsx\n  - \"bad\n  - [nested]\n";
        assert_eq!(parse_memory(damaged).history, vec![r"c:\ok.xlsx".to_string()]);
        assert_eq!(parse_memory("\u{feff}history:\n  - c:\\bom.xlsx\n").history, vec![r"c:\bom.xlsx".to_string()]);
    }

    #[test]
    fn hostile_memory_input_never_panics() {
        let inputs = [
            "",
            "history",
            "history:",
            "history: [",
            "history: [\"unterminated",
            "history: [a,,b,]",
            "history: [a # c",
            "history:\n  - ",
            "history:\n  - \"bad",
            "history:\n\t- c:\\tab.xlsx",
            ":::\n- x",
            "\u{feff}history:\n  - c:\\bom.xlsx\n",
            "history: {a: b}\n  - x",
            "history: [🦀, \"\\uD800\"]",
            "history:\n  - c:\\a.xlsx\n    nested: - nope\n  - c:\\b.xlsx\n",
            "favourite",
            "favourite:",
            "favourite: [\"unterminated",
            "favourite:\n  - \"bad",
            "favourite:\n\t- x",
            "filespace:",
            "filespace: {",
            "filespace: {width: }",
            "filespace: {width: soon}",
            "filespace: [1, 2]",
            "filespace:\n  width: NaN\n  width: -1",
            "filespace:\n  width: 1e999\n  nested: {width: 100}",
            "favourite:\n  - c:\\a.xlsx\nfilespace:\n  width: 320\nhistory:\n  - c:\\h.xlsx\n  - c:\\i.xlsx\n",
        ];
        for text in inputs {
            let parsed = parse_memory(text);
            assert!(parsed.history.len() <= MAX_HISTORY);
            assert!(parsed.favourite.len() <= MAX_FAVOURITE);
        }
    }

    #[test]
    fn render_memory_uses_plain_windows_paths_and_roundtrips() {
        let memory = Memory { history: vec![r"c:\abc\def\note.xlsx".to_string(), r"c:\abc\def\note2.xlsx".to_string()], ..Memory::default() };
        assert_eq!(render_memory(&memory), "history:\n  - c:\\abc\\def\\note.xlsx\n  - c:\\abc\\def\\note2.xlsx\n");
        assert_eq!(parse_memory(&render_memory(&memory)), memory);
        assert_eq!(render_memory(&Memory::default()), "history: []\n");
        assert_eq!(parse_memory(&render_memory(&Memory::default())), Memory::default());
    }

    #[test]
    fn render_memory_quotes_only_unsafe_scalars_and_roundtrips() {
        let history = vec![
            r"c:\plain#hash.xlsx".to_string(),
            r"c:\a b\note #1.xlsx".to_string(),
            "  leading-space.xlsx".to_string(),
            "trailing-space.xlsx ".to_string(),
            "#hash-start.xlsx".to_string(),
            r"c:\a\trail:".to_string(),
            r"c:\a\colon: space.xlsx".to_string(),
            "line\nbreak.xlsx".to_string(),
            "tab\there.xlsx".to_string(),
            "\"quote-start.xlsx".to_string(),
            r#"c:\a "b" #c.xlsx"#.to_string(),
            "'single-quote-start.xlsx".to_string(),
            "-dash-start.xlsx".to_string(),
            "[bracket].xlsx".to_string(),
            "&anchor.xlsx".to_string(),
            "O'Brien.xlsx".to_string(),
            "true".to_string(),
            "123".to_string(),
            String::new(),
        ];
        // Held in `favourite` (which has no five-entry limit) so every quoting case is rendered.
        let rendered = render_memory(&Memory { favourite: history.clone(), ..Memory::default() });
        assert_eq!(parse_memory(&rendered), Memory { favourite: history.clone(), ..Memory::default() });
        // Ordinary Windows paths and safe interior `#`/apostrophes stay plain.
        assert!(rendered.contains("  - c:\\plain#hash.xlsx\n"), "{rendered}");
        assert!(rendered.contains("  - O'Brien.xlsx\n"), "{rendered}");
        // Values that would change YAML meaning are double-quoted and escaped.
        assert!(rendered.contains("  - \"c:\\\\a b\\\\note #1.xlsx\"\n"), "{rendered}");
        assert!(rendered.contains("  - \"line\\nbreak.xlsx\"\n"), "{rendered}");
        assert!(rendered.contains("  - \"\\\"quote-start.xlsx\"\n"), "{rendered}");
        assert!(rendered.contains("  - \"c:\\\\a \\\"b\\\" #c.xlsx\"\n"), "{rendered}");
        assert!(rendered.contains("  - \"-dash-start.xlsx\"\n"), "{rendered}");
        assert!(rendered.contains("  - \"true\"\n"), "{rendered}");
        assert!(rendered.contains("  - \"\"\n"), "{rendered}");
    }

    #[test]
    fn path_key_normalizes_paths_that_do_not_exist() {
        assert_eq!(path_key(""), "");
        let base = r"c:\gridcraft-no-such-dir-7f3a\sub\file.xlsx";
        let alternate = "c:/gridcraft-no-such-dir-7f3a/sub/file.xlsx";
        assert_eq!(path_key(base), path_key(alternate));
        assert_eq!(path_key(r"c:\gridcraft-no-such-dir-7f3a\sub\"), path_key("c:/gridcraft-no-such-dir-7f3a/sub"));
        if cfg!(windows) {
            assert_eq!(path_key(r"C:\GRIDCRAFT-NO-SUCH-DIR-7F3A\SUB\FILE.XLSX"), path_key(base));
        } else {
            assert_ne!(path_key(base), path_key(r"c:\gridcraft-no-such-dir-7f3a\sub\FILE.xlsx"));
        }
    }

    #[test]
    fn path_key_canonicalizes_an_existing_file() {
        let existing = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let alternate = concat!(env!("CARGO_MANIFEST_DIR"), "/./Cargo.toml");
        let Ok(canonical) = std::fs::canonicalize(existing) else {
            return;
        };
        let expected = canonical.to_string_lossy().into_owned();
        assert_eq!(path_key(existing), expected);
        assert_eq!(path_key(alternate), expected);
        if cfg!(windows) {
            assert_eq!(path_key(&existing.to_ascii_uppercase()), expected);
        }
    }

    #[test]
    fn remember_moves_to_front_dedupes_and_caps() {
        let a = r"c:\gridcraft-history-test\a.xlsx".to_string();
        let b = r"c:\gridcraft-history-test\b.xlsx".to_string();
        let c = r"c:\gridcraft-history-test\c.xlsx".to_string();
        let mut history = vec![a.clone(), b.clone(), c.clone()];
        remember(&mut history, &b);
        assert_eq!(history, vec![b.clone(), a.clone(), c.clone()]);

        // Slash direction names the same path on every platform; (on Windows) so does ASCII case.
        let mut history = vec![a.clone(), b.clone()];
        remember(&mut history, r"c:/gridcraft-history-test/b.xlsx");
        assert_eq!(history, vec![r"c:/gridcraft-history-test/b.xlsx".to_string(), a.clone()]);
        if cfg!(windows) {
            let mut history = vec![a.clone()];
            remember(&mut history, r"C:\GRIDCRAFT-HISTORY-TEST\A.XLSX");
            assert_eq!(history, vec![r"C:\GRIDCRAFT-HISTORY-TEST\A.XLSX".to_string()]);
        }

        // Existing duplicates are collapsed so the remembered list has none.
        let mut history = vec![a.clone(), b.clone(), a.clone()];
        remember(&mut history, &c);
        assert_eq!(history, vec![c.clone(), a.clone(), b.clone()]);

        // An empty path is not a file and is ignored.
        let mut history = vec![a.clone()];
        remember(&mut history, "");
        assert_eq!(history, vec![a.clone()]);

        let mut history = Vec::new();
        for i in 0..(MAX_HISTORY + 20) {
            remember(&mut history, &format!(r"c:\gridcraft-history-test\note{i}.xlsx"));
        }
        assert_eq!(history.len(), MAX_HISTORY);
        assert_eq!(history[0], format!(r"c:\gridcraft-history-test\note{}.xlsx", MAX_HISTORY + 19));
        assert_eq!(history[MAX_HISTORY - 1], r"c:\gridcraft-history-test\note20.xlsx");
    }

    /// A fresh, uniquely named directory under the system temp folder; callers remove it.
    fn temp_root(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("gridcraft-file-memory-{}-{tag}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b"x").unwrap();
    }

    #[test]
    fn hex_colours_accept_short_and_long_forms_and_reject_junk() {
        assert_eq!(parse_hex_color("#009933"), Some([0x00, 0x99, 0x33]));
        assert_eq!(parse_hex_color("009933"), Some([0x00, 0x99, 0x33]));
        assert_eq!(parse_hex_color("#09f"), Some([0x00, 0x99, 0xFF]));
        assert_eq!(parse_hex_color("  #AbCdEf "), Some([0xAB, 0xCD, 0xEF]));
        assert_eq!(parse_hex_color("000"), Some([0, 0, 0]));
        for bad in ["", "#", "#12", "#1234", "#12345", "#1234567", "red", "#ggg", "##fff", "🦀"] {
            assert_eq!(parse_hex_color(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn filespace_margin_accepts_one_two_or_four_values_and_clamps() {
        let margin = |yaml: &str| parse_settings(yaml).filespace.margin;
        assert_eq!(margin("local:\n  display:\n    filespace:\n      margin: [1, 2, 3, 4]\n"), RowMargin { top: 1, right: 2, bottom: 3, left: 4 });
        // One value sets all sides; two set [vertical, horizontal].
        assert_eq!(margin("local:\n  display:\n    filespace:\n      margin: [5]\n"), RowMargin { top: 5, right: 5, bottom: 5, left: 5 });
        assert_eq!(margin("local:\n  display:\n    filespace:\n      margin: [3, 7]\n"), RowMargin { top: 3, right: 7, bottom: 3, left: 7 });
        let user = margin("local:\n  display:\n    filespace:\n      margin: [1, 0, 1, 0] # spacing around each list item\n");
        assert_eq!(user, RowMargin { top: 1, right: 0, bottom: 1, left: 0 });
        assert!(!user.is_zero());
        assert!(RowMargin::default().is_zero());
        assert!(margin("local:\n  display:\n    filespace:\n      dock: right\n").is_zero(), "a missing margin is zero");

        // Values are clamped to 0..=200; a negative or non-numeric side counts as zero.
        assert_eq!(
            margin("local:\n  display:\n    filespace:\n      margin: [999, -4, 200, soon]\n"),
            RowMargin { top: 200, right: 0, bottom: 200, left: 0 }
        );
        // A malformed count keeps the default zeros.
        assert!(margin("local:\n  display:\n    filespace:\n      margin: [1, 2, 3]\n").is_zero());
        assert!(margin("local:\n  display:\n    filespace:\n      margin: []\n").is_zero());
        assert!(margin("local:\n  display:\n    filespace:\n      margin: wide\n").is_zero());

        // Block sequence items work too.
        let block = "local:\n  display:\n    filespace:\n      margin:\n        - 1\n        - 0\n        - 1\n        - 0\n";
        assert_eq!(margin(block), RowMargin { top: 1, right: 0, bottom: 1, left: 0 });
        // Flow mappings, nested and inline.
        assert_eq!(margin("local: {display: {filespace: {margin: [1, 0, 1, 0]}}}"), RowMargin { top: 1, right: 0, bottom: 1, left: 0 });
        let block_flow = margin("local:\n  display:\n    filespace: {dock: right, margin: [2, 4]}\n");
        assert_eq!(block_flow, RowMargin { top: 2, right: 4, bottom: 2, left: 4 });
    }

    #[test]
    fn reload_hint_parses_top_level_local_and_display_spellings() {
        let hint = |yaml: &str| parse_settings(yaml).reload_hint;
        assert_eq!(ReloadHint::default(), ReloadHint { on_ms: 100, off_ms: 400, count: 3 });
        assert_eq!(hint(""), ReloadHint::default());
        assert_eq!(hint("reload-hint: [250, 600, 5]\n"), ReloadHint { on_ms: 250, off_ms: 600, count: 5 });
        // Block sequence form.
        assert_eq!(hint("reload-hint:\n  - 250\n  - 600\n  - 5\n"), ReloadHint { on_ms: 250, off_ms: 600, count: 5 });
        // Inside local and local.display, which override the top-level value. A partial list only
        // replaces the fields it names.
        assert_eq!(
            hint("reload-hint: [250, 600, 5]\nlocal:\n  reload-hint: [40]\n  display:\n    reload-hint: [50, 80]\n"),
            ReloadHint { on_ms: 50, off_ms: 80, count: 5 }
        );
        assert_eq!(
            hint("local:\n  display:\n    reload-hint: [50, 80, 2]\n  reload-hint: [40, 60, 9]\n"),
            ReloadHint { on_ms: 50, off_ms: 80, count: 2 },
            "local.display overrides local even when local comes later in the file"
        );
        // Flow mappings.
        assert_eq!(hint("local: {reload-hint: [10, 20, 2]}"), ReloadHint { on_ms: 10, off_ms: 20, count: 2 });
        assert_eq!(hint("local: {display: {reload-hint: [10, 20, 2]}}"), ReloadHint { on_ms: 10, off_ms: 20, count: 2 });
        // Clamping.
        assert_eq!(hint("reload-hint: [0, 99999, 999]\n"), ReloadHint { on_ms: 1, off_ms: 10_000, count: 50 });
        assert_eq!(hint("reload-hint: [-5, -1, -2]\n"), ReloadHint { on_ms: 1, off_ms: 0, count: 0 });
        // Malformed fields keep their default (or earlier) value; a non-sequence changes nothing.
        assert_eq!(hint("reload-hint: [soon, 500, 4]\n"), ReloadHint { on_ms: 100, off_ms: 500, count: 4 });
        assert_eq!(hint("reload-hint: [200]\n"), ReloadHint { on_ms: 200, off_ms: 400, count: 3 });
        assert_eq!(hint("reload-hint: nope\n"), ReloadHint::default());
        assert_eq!(hint("reload-hint: [200, 300, 2]\nlocal: {reload-hint: nope}\n"), ReloadHint { on_ms: 200, off_ms: 300, count: 2 });
    }

    #[test]
    fn paths_are_read_and_expand_in_favourite_patterns() {
        let text = "local:\n  path:\n    drive1: \"d:\\\\drive1\"\n    drive2: d:\\drive2\n    drive3: /tmp/three\n";
        let parsed = parse_settings(text);
        assert_eq!(
            parsed.paths,
            vec![
                ("drive1".to_string(), r"d:\drive1".to_string()),
                ("drive2".to_string(), r"d:\drive2".to_string()),
                ("drive3".to_string(), "/tmp/three".to_string()),
            ]
        );
        // Flow mapping form.
        let flow = parse_settings(r#"local: {path: {drive1: "d:\\drive1", drive3: "/tmp/x"}}"#);
        assert_eq!(flow.paths, vec![("drive1".to_string(), r"d:\drive1".to_string()), ("drive3".to_string(), "/tmp/x".to_string())]);
        // A repeated key takes the last value, in place.
        let dup = parse_settings("local:\n  path:\n    a: one\n    b: keep\n    a: two\n");
        assert_eq!(dup.paths, vec![("a".to_string(), "two".to_string()), ("b".to_string(), "keep".to_string())]);

        let paths = vec![("drive1".to_string(), r"d:\drive1".to_string()), ("drive3".to_string(), "/mnt/three".to_string())];
        assert_eq!(expand_pattern(r"{path.drive1}\e*.xlsx", &paths, r"c:\app"), r"d:\drive1\e*.xlsx");
        assert_eq!(expand_pattern("{path.drive3}/e3.xlsx", &paths, r"c:\app"), "/mnt/three/e3.xlsx");
        assert_eq!(expand_pattern("{pwd}/e.xlsx", &paths, r"c:\app"), r"c:\app/e.xlsx");
        assert_eq!(expand_pattern("{path.drive1}/{path.drive3}/{pwd}", &paths, "P"), r"d:\drive1//mnt/three/P");
        // Unknown placeholders stay visible; plain text is unchanged.
        assert_eq!(expand_pattern("{path.missing}/x.xlsx", &paths, r"c:\app"), "{path.missing}/x.xlsx");
        assert_eq!(expand_pattern("{pwd}", &paths, ""), "");
        assert_eq!(expand_pattern("plain.xlsx", &paths, r"c:\app"), "plain.xlsx");
        assert_eq!(expand_pattern("", &paths, r"c:\app"), "");
    }

    #[test]
    fn favourite_list_parses_block_and_flow_forms_and_colours() {
        // Block sequence of flow maps: the user's shape. Quoted Windows paths keep `\e` and `\d`.
        let block = r##"local:
  favourite:
    list:
      - { fontcolor: "#000000", backcolor: "#009933", file: "{path.drive1}\\e*.xlsx" }
      - { backcolor: "#009933", file: "{path.drive2}\\e2.xlsx" }
      - { backcolor: "#009933", file: "{path.drive3}/e3.xlsx" }
"##;
        let parsed = parse_settings(block);
        assert_eq!(
            parsed.favourite_list,
            vec![
                FavouriteItem {
                    file: r"{path.drive1}\e*.xlsx".to_string(),
                    font_color: Some("#000000".to_string()),
                    back_color: Some("#009933".to_string()),
                },
                FavouriteItem { file: r"{path.drive2}\e2.xlsx".to_string(), font_color: None, back_color: Some("#009933".to_string()) },
                FavouriteItem { file: "{path.drive3}/e3.xlsx".to_string(), font_color: None, back_color: Some("#009933".to_string()) },
            ]
        );
        // Unknown double-quote escapes in a Windows path stay backslash + letter.
        let windows = "local:\n  favourite:\n    list:\n      - { file: \"d:\\drive1\\data.xlsx\" }\n";
        assert_eq!(parse_settings(windows).favourite_list[0].file, r"d:\drive1\data.xlsx");
        // Flow sequence of flow maps.
        let flow = r##"local: {favourite: {list: [{file: "a.xlsx", fontcolor: "#abc"}, {file: "b.xlsx", backcolor: "#123456"}]}}"##;
        assert_eq!(
            parse_settings(flow).favourite_list,
            vec![
                FavouriteItem { file: "a.xlsx".to_string(), font_color: Some("#abc".to_string()), back_color: None },
                FavouriteItem { file: "b.xlsx".to_string(), font_color: None, back_color: Some("#123456".to_string()) },
            ]
        );
        // Block mappings with the other keys on indented lines, plus colour aliases.
        let maps = r##"local:
  favourite:
    list:
      - file: "one.xlsx"
        fontcolor: "#111111"
        backcolor: "#222222"
      - file: two.xlsx
        font-color: "#abc"
        backColor: "#ABCDEF"
"##;
        let parsed = parse_settings(maps);
        assert_eq!(parsed.favourite_list.len(), 2);
        assert_eq!(parsed.favourite_list[0].file, "one.xlsx");
        assert_eq!(parsed.favourite_list[0].font_color.as_deref(), Some("#111111"));
        assert_eq!(parsed.favourite_list[0].back_color.as_deref(), Some("#222222"));
        assert_eq!(parsed.favourite_list[1].file, "two.xlsx");
        assert_eq!(parsed.favourite_list[1].font_color.as_deref(), Some("#abc"));
        assert_eq!(parsed.favourite_list[1].back_color.as_deref(), Some("#ABCDEF"));
        // Entries without a non-empty `file` are skipped; the row format beside the list is kept.
        let missing = r##"local:
  favourite:
    name: "FAV {fn}"
    dir: "[{dir}]"
    list:
      - { backcolor: "#009933" }
      - { file: "", fontcolor: "#000000" }
      - { file: "kept.xlsx" }
"##;
        let parsed = parse_settings(missing);
        assert_eq!(parsed.favourite_list, vec![FavouriteItem { file: "kept.xlsx".to_string(), font_color: None, back_color: None }]);
        assert_eq!(parsed.favourite, RowFormat::Lines { name: "FAV {fn}".to_string(), dir: "[{dir}]".to_string() });
        // An empty or malformed list keeps an empty list.
        assert!(parse_settings("local:\n  favourite:\n    list: []\n").favourite_list.is_empty());
        assert!(parse_settings("local:\n  favourite:\n    list: nope\n").favourite_list.is_empty());
        // At most MAX_FAVOURITE entries are kept.
        let mut many = String::from("local:\n  favourite:\n    list:\n");
        for i in 0..(MAX_FAVOURITE + 5) {
            many.push_str(&format!("      - {{ file: \"f{i}.xlsx\" }}\n"));
        }
        let parsed = parse_settings(&many);
        assert_eq!(parsed.favourite_list.len(), MAX_FAVOURITE);
        assert_eq!(parsed.favourite_list[0].file, "f0.xlsx");
    }

    #[test]
    fn favourite_files_resolves_exact_and_glob_patterns_and_dedupes() {
        let root = temp_root("fav-files");
        let folder = root.join("books");
        for name in ["e1.xlsx", "e2.xlsx", "e3.xlsx", "E4.XLSX", "solo.xlsx", "relative.xlsx", "pwdonly.xlsx", "notes.txt"] {
            touch(&folder.join(name));
        }
        std::fs::create_dir_all(folder.join("nested")).unwrap();
        let folder_text = folder.to_string_lossy().replace('\\', "/");
        let text = format!(
            "local:\n  path:\n    books: \"{folder_text}\"\n  favourite:\n    list:\n      - {{ file: \"{{path.books}}/e*.xlsx\", fontcolor: \"#000000\", backcolor: \"#009933\" }}\n      - {{ file: \"{{path.books}}/solo.xlsx\", backcolor: \"#123456\" }}\n      - {{ file: \"books/relative.xlsx\", backcolor: \"#010203\" }}\n      - {{ file: \"{{pwd}}/books/pwdonly.xlsx\" }}\n      - {{ file: \"{{path.books}}/e1.xlsx\" }}\n      - {{ file: \"{{pwd}}/books/solo.xlsx\", fontcolor: \"#ffffff\" }}\n      - {{ file: \"{{path.books}}/z*.xlsx\" }}\n      - {{ file: \"{{path.books}}/missing.xlsx\" }}\n      - {{ file: \"{{path.books}}/*/nested.xlsx\" }}\n"
        );
        let formats = parse_settings(&text);
        let files = favourite_files(&formats, &root);
        let names: Vec<String> = files.iter().map(|file| Path::new(&file.path).file_name().unwrap().to_string_lossy().into_owned()).collect();
        // The glob matches case-insensitively, sorted by name; the exact files follow in list
        // order; duplicate spellings (including via {pwd}) are dropped; missing files and a
        // wildcard folder are skipped.
        assert_eq!(names, vec!["e1.xlsx", "e2.xlsx", "e3.xlsx", "E4.XLSX", "solo.xlsx", "relative.xlsx", "pwdonly.xlsx"]);
        assert!(files.iter().take(4).all(|file| file.font_color == Some([0, 0, 0]) && file.back_color == Some([0x00, 0x99, 0x33])));
        assert_eq!(files[4].font_color, None);
        assert_eq!(files[4].back_color, Some([0x12, 0x34, 0x56]));
        assert_eq!(files[5].back_color, Some([0x01, 0x02, 0x03]));
        assert_eq!(files[6].font_color, None);
        assert_eq!(files[6].back_color, None);
        assert!(files.iter().all(|file| Path::new(&file.path).is_absolute() && Path::new(&file.path).is_file()));

        // `?` matches exactly one character.
        let question = parse_settings(&format!(
            "local:\n  path:\n    books: \"{folder_text}\"\n  favourite:\n    list:\n      - {{ file: \"{{path.books}}/e?.xlsx\" }}\n"
        ));
        let names: Vec<String> =
            favourite_files(&question, &root).iter().map(|file| Path::new(&file.path).file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["e1.xlsx", "e2.xlsx", "e3.xlsx", "E4.XLSX"]);

        // The total is capped at MAX_FAVOURITE even when one pattern matches more files.
        let many_dir = folder.join("many");
        std::fs::create_dir_all(&many_dir).unwrap();
        for i in 0..(MAX_FAVOURITE + 5) {
            touch(&many_dir.join(format!("m{i:03}.xlsx")));
        }
        let capped = parse_settings(&format!(
            "local:\n  path:\n    books: \"{folder_text}\"\n  favourite:\n    list:\n      - {{ file: \"{{path.books}}/many/m*.xlsx\" }}\n"
        ));
        let capped = favourite_files(&capped, &root);
        assert_eq!(capped.len(), MAX_FAVOURITE);
        assert!(capped.iter().all(|file| Path::new(&file.path).is_file()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_documented_settings_sample_parses_and_resolves_its_favourites() {
        let root = temp_root("sample");
        for (dir, names) in [("drive1", &["e1.xlsx", "e2.xlsx"][..]), ("drive2", &["e2.xlsx"][..]), ("drive3", &["e3.xlsx", "e4.xlsx"][..])] {
            for name in names {
                touch(&root.join(dir).join(name));
            }
        }
        let root_text = root.to_string_lossy().replace('\\', "/");
        let text = r##"
local:
  display:
    filespace:
      dock: right
      hidetime: 5
      margin: [1, 0, 1, 0]
  favourite:
    name: "{fne}"
    dir:  "[{dir}]"
    list:
      - { fontcolor: "#000000", backcolor: "#009933", file: "{path.drive1}\\e*.xlsx" }
      - { backcolor: "#009933", file: "{path.drive2}\\e2.xlsx" }
      - { backcolor: "#009933", file: "{path.drive3}/e3.xlsx" }
  path:
    drive1: "@ROOT@/drive1"
    drive2: "@ROOT@/drive2"
    drive3: "@ROOT@/drive3"
reload-hint: [100, 400, 3]
history:
  name: "{fne}"
  dir:  "  [{dir}]"
"##
        .replace("@ROOT@", &root_text);
        let formats = parse_settings(&text);
        assert_eq!(
            formats.filespace,
            Filespace { dock: Dock::Right, hide_after_ms: 5000, margin: RowMargin { top: 1, right: 0, bottom: 1, left: 0 } }
        );
        assert_eq!(formats.favourite, RowFormat::Lines { name: "{fne}".to_string(), dir: "[{dir}]".to_string() });
        assert_eq!(formats.history, RowFormat::Lines { name: "{fne}".to_string(), dir: "  [{dir}]".to_string() });
        assert_eq!(formats.history.lines("c:/a/diag.xlsx"), ("diag.xlsx".to_string(), Some("  [c:/a]".to_string())));
        assert_eq!(formats.reload_hint, ReloadHint::default());
        assert_eq!(formats.paths.len(), 3);
        assert_eq!(formats.favourite_list.len(), 3);

        let files = favourite_files(&formats, &root);
        let names: Vec<String> = files.iter().map(|file| Path::new(&file.path).file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["e1.xlsx", "e2.xlsx", "e2.xlsx", "e3.xlsx"]);
        assert_eq!(files[0].font_color, Some([0, 0, 0]));
        assert_eq!(files[0].back_color, Some([0x00, 0x99, 0x33]));
        assert_eq!(files[1].back_color, Some([0x00, 0x99, 0x33]), "the drive1 glob keeps its colours on every match");
        assert_eq!(files[2].font_color, None);
        assert_eq!(files[2].back_color, Some([0x00, 0x99, 0x33]));
        assert_eq!(files[3].back_color, Some([0x00, 0x99, 0x33]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn directory_lines_keep_their_leading_spaces() {
        let format = RowFormat::default();
        assert_eq!(format.lines(r"c:\abc\def\diag.xlsx"), ("diag.xlsx".to_string(), Some(r"  [c:\abc\def]".to_string())));
        assert_eq!(format.label(r"c:\abc\def\diag.xlsx"), r"diag.xlsx   [c:\abc\def]");
        // No folder: no directory line, even with the default's brackets.
        assert_eq!(format.lines("diag.xlsx"), ("diag.xlsx".to_string(), None));
        // Trailing whitespace is trimmed; leading whitespace comes from the template.
        let custom = RowFormat::Lines { name: "  {fne}  ".to_string(), dir: "    [{dir}]  ".to_string() };
        assert_eq!(custom.lines("c:/a/diag.xlsx"), ("diag.xlsx".to_string(), Some("    [c:/a]".to_string())));
        assert_eq!(custom.label("c:/a/diag.xlsx"), "diag.xlsx     [c:/a]");
        // A whitespace-only directory template leaves the line out.
        assert_eq!(RowFormat::Lines { name: "{fne}".to_string(), dir: "   ".to_string() }.lines("c:/a/diag.xlsx"), ("diag.xlsx".to_string(), None));
        assert_eq!(
            RowFormat::Lines { name: "{fne}".to_string(), dir: "[{dir}]".to_string() }.lines("c:/a/diag.xlsx"),
            ("diag.xlsx".to_string(), Some("[c:/a]".to_string()))
        );
        // The setting's `dir` template keeps its leading spaces after parsing.
        let parsed = parse_settings("local:\n  history:\n    name: \"{fne}\"\n    dir: \"  [{dir}]\"\n");
        assert_eq!(parsed.history.lines(r"c:\abc\def\diag.xlsx"), ("diag.xlsx".to_string(), Some(r"  [c:\abc\def]".to_string())));
        // The earlier one-line form still trims around the split.
        assert_eq!(split_entry("{fne} [{dir}]", "c:/a/diag.xlsx"), ("diag.xlsx".to_string(), Some("[c:/a]".to_string())));
    }

    #[test]
    fn forget_removes_every_entry_with_the_same_key() {
        let a = r"c:\gridcraft-history-test\a.xlsx".to_string();
        let b = r"c:\gridcraft-history-test\b.xlsx".to_string();
        let mut history = vec![a.clone(), b.clone(), a.clone(), "c:/gridcraft-history-test/a.xlsx".to_string()];
        forget(&mut history, "c:/gridcraft-history-test/a.xlsx");
        assert_eq!(history, vec![b.clone()]);
        forget(&mut history, r"c:\gridcraft-history-test\b.xlsx");
        assert!(history.is_empty());
        if cfg!(windows) {
            let mut history = vec![a, b.clone()];
            forget(&mut history, r"C:\GRIDCRAFT-HISTORY-TEST\A.XLSX");
            assert_eq!(history, vec![b]);
        }
        // Default formats still work for an empty history.
        assert_eq!(parse_memory(&render_memory(&Memory::default())), Memory::default());
    }
}
