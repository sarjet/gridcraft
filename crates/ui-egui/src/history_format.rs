//! Formatting of operation-history rows from the user's `display.history` templates.
//!
//! `setting.yaml`'s `display.history` is a list of `{item, fmt}` entries. `item` names the kind
//! of operation (`modify`, `format`, `forecolor`, `backcolor`, `clear`, `copy`, `cut`, `paste`,
//! `delete`, `insert`, `add`, `rename`); `fmt` is a template with `{src}`, `{dst}`, `{A}`, `{B}`,
//! `{style}`, `{count}` and `{item}` placeholders, optional Python-style padding (`{A:^5}`),
//! `{{`/`}}` escapes and newline-separated lines. Items without an entry use the built-in
//! defaults below.
//!
//! Colour placeholders (the `forecolor` and `backcolor` items) render as coloured squares chosen
//! from the nine-square palette nearest to the cell's actual colour: red, orange, yellow, green,
//! blue, purple, black, white and brown; automatic/no colour is the white square.

use crate::i18n::Language;

/// One of the nine colour squares operation history uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Black,
    White,
    Brown,
}

impl Palette {
    /// The square's colour (also what nearest-colour matching compares against).
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Palette::Red => [244, 67, 54],
            Palette::Orange => [255, 152, 0],
            Palette::Yellow => [255, 235, 59],
            Palette::Green => [76, 175, 80],
            Palette::Blue => [33, 150, 243],
            Palette::Purple => [156, 39, 176],
            Palette::Black => [33, 33, 33],
            Palette::White => [255, 255, 255],
            Palette::Brown => [121, 85, 72],
        }
    }

    /// The translated colour name, used in the accessible name so colour is never the only
    /// signal (e.g. "orange" / "橙色").
    pub fn label(self, lang: Language) -> &'static str {
        lang.tr(match self {
            Palette::Red => "red",
            Palette::Orange => "orange",
            Palette::Yellow => "yellow",
            Palette::Green => "green",
            Palette::Blue => "blue",
            Palette::Purple => "purple",
            Palette::Black => "black",
            Palette::White => "white",
            Palette::Brown => "brown",
        })
    }
}

/// The palette square nearest to `hex` (`#RRGGBB`/`#RGB`); `None` or an unreadable value is the
/// white square (no colour / automatic).
pub fn palette_for_hex(hex: Option<&str>) -> Palette {
    let Some(rgb) = hex.and_then(parse_hex) else { return Palette::White };
    const ALL: [Palette; 9] = [
        Palette::Red,
        Palette::Orange,
        Palette::Yellow,
        Palette::Green,
        Palette::Blue,
        Palette::Purple,
        Palette::Black,
        Palette::White,
        Palette::Brown,
    ];
    let mut best = Palette::White;
    let mut best_d = u32::MAX;
    for p in ALL {
        let c = p.rgb();
        // Weighted RGB distance: green differences matter most to the eye.
        let dr = i32::from(rgb[0]) - i32::from(c[0]);
        let dg = i32::from(rgb[1]) - i32::from(c[1]);
        let db = i32::from(rgb[2]) - i32::from(c[2]);
        let d = (2 * dr * dr + 4 * dg * dg + 3 * db * db) as u32;
        if d < best_d {
            best_d = d;
            best = p;
        }
    }
    best
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let h = text.trim().trim_start_matches('#');
    let h = if h.len() == 8 { h.get(2..)? } else { h };
    match h.len() {
        6 => Some([
            u8::from_str_radix(h.get(0..2)?, 16).ok()?,
            u8::from_str_radix(h.get(2..4)?, 16).ok()?,
            u8::from_str_radix(h.get(4..6)?, 16).ok()?,
        ]),
        3 => {
            let r = u8::from_str_radix(h.get(0..1)?, 16).ok()?;
            let g = u8::from_str_radix(h.get(1..2)?, 16).ok()?;
            let b = u8::from_str_radix(h.get(2..3)?, 16).ok()?;
            Some([r * 17, g * 17, b * 17])
        }
        _ => None,
    }
}

/// One rendered piece of a history line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Ordinary text, including padding spaces.
    Text(String),
    /// A coloured square: `hex` is the cell's actual colour when it has one (shown in the
    /// accessible name); `palette` is the nearest square actually painted.
    Square { palette: Palette, hex: Option<String> },
}

/// One rendered line (a template may produce several, separated by newlines).
pub type TemplateLine = Vec<Piece>;

/// The values a template can use for one operation.
#[derive(Clone, Debug, Default)]
pub struct Placeholders<'a> {
    pub src: &'a str,
    pub dst: &'a str,
    /// Raw old/new display: a value for `modify`, a style value for `format`, a colour
    /// (`#RRGGBB` or `None`) for `forecolor`/`backcolor`.
    pub a: Option<&'a str>,
    pub b: Option<&'a str>,
    /// For `format`: the style property's English name (`Font Size`, `Font`, ...).
    pub style: &'a str,
    pub count: Option<u64>,
    /// The cell text preview the engine put on the op (`cellText`), for `{CellText}` /
    /// `{CellText[0:7]}`.
    pub cell_text: &'a str,
}

/// The built-in template for `item`, in English (translated through `Language::tr` when no
/// `display.history` entry overrides it).
pub fn default_template(item: &str) -> Option<&'static str> {
    Some(match item {
        "modify" => "{src}: {A}\n{dst}: {B}",
        "format" => "Format [{style}]: {A} -> {B}",
        "forecolor" => "{src}: ✔️Foreground Color {A} -> {B}",
        "backcolor" => "{src}: ☑️Background Color {A} -> {B}",
        "clear" => "{src}: Clear",
        "copy" => "{src}: Copy\n{dst}: Paste",
        "cut" => "{src}: Cut\n{dst}: Paste",
        "paste" => "{dst}: Paste",
        "delete" => "{src}: Delete",
        "insert" => "{src}: Insert",
        "add" => "{src}: Add",
        "rename" => "{src} -> {dst}: Rename",
        _ => return None,
    })
}

/// The item names `display.history` understands, in documentation order.
pub const ITEMS: [&str; 12] = ["modify", "format", "forecolor", "backcolor", "clear", "copy", "cut", "paste", "delete", "insert", "add", "rename"];

/// The accessible description of a colour square: its palette name, and the actual colour when
/// there is one.
pub fn square_label(palette: Palette, hex: Option<&str>, lang: Language) -> String {
    match hex {
        Some(hex) => format!("{} ({hex})", palette.label(lang)),
        None => palette.label(lang).to_string(),
    }
}

/// Formats `template` for the operation `item` and its placeholder values, producing lines of
/// pieces. Padding specs (`{A:^5}`, `{B:<3}`, like the row formats) count characters; a colour
/// square counts as one character.
pub fn format_template(template: &str, item: &str, values: &Placeholders<'_>, lang: Language) -> Vec<TemplateLine> {
    // Variation selectors only make the symbols pick an emoji font; history rows draw their own
    // coloured squares, so strip them before laying text out. A written `\n` also splits lines.
    let template = template.replace('\u{fe0f}', "").replace("\\n", "\n");
    let mut out = Vec::new();
    for raw_line in template.split('\n') {
        let chars: Vec<char> = raw_line.chars().collect();
        let mut line: TemplateLine = Vec::new();
        let mut text = String::new();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '{' if chars.get(i + 1) == Some(&'{') => {
                    text.push('{');
                    i += 2;
                }
                '}' if chars.get(i + 1) == Some(&'}') => {
                    text.push('}');
                    i += 2;
                }
                '{' => {
                    let close = (i + 1..chars.len()).find(|&j| chars[j] == '}');
                    let Some(close) = close else {
                        text.push('{');
                        i += 1;
                        continue;
                    };
                    let inner: String = chars[i + 1..close].iter().collect();
                    let (name, spec) = split_placeholder(&inner);
                    match placeholder(name, spec, item, values, lang) {
                        Some(pieces) => {
                            if !text.is_empty() {
                                line.push(Piece::Text(std::mem::take(&mut text)));
                            }
                            line.extend(pieces);
                        }
                        None => {
                            for ch in &chars[i..=close] {
                                text.push(*ch);
                            }
                        }
                    }
                    i = close + 1;
                }
                ch => {
                    text.push(ch);
                    i += 1;
                }
            }
        }
        if !text.is_empty() {
            line.push(Piece::Text(text));
        }
        // Merge adjacent text pieces so a line is a few runs rather than one per placeholder.
        let mut merged: TemplateLine = Vec::new();
        for piece in line {
            match (merged.last_mut(), piece) {
                (Some(Piece::Text(prev)), Piece::Text(next)) => prev.push_str(&next),
                (_, piece) => merged.push(piece),
            }
        }
        let line = merged;
        let audible = line.iter().any(|p| match p {
            Piece::Square { .. } => true,
            Piece::Text(t) => !t.trim().is_empty(),
        });
        if audible {
            out.push(line);
        }
    }
    out
}

/// Splits the inside of `{...}` into its name and optional format spec. A `CellText[...]` name
/// contains a colon of its own, so its bracket is found first and the spec follows `]:`.
fn split_placeholder(inner: &str) -> (&str, Option<&str>) {
    let trimmed = inner.trim();
    if trimmed.starts_with("CellText[")
        && let Some(close) = trimmed.find(']')
    {
        let name = &trimmed[..=close];
        let rest = trimmed[close + 1..].trim_start();
        return match rest.strip_prefix(':') {
            Some(spec) => (name, Some(spec)),
            None => (name, None),
        };
    }
    match trimmed.split_once(':') {
        Some((name, spec)) => (name.trim(), Some(spec)),
        None => (trimmed, None),
    }
}

/// Resolves one placeholder to its padded pieces (`None` for an unknown name, left literal).
fn placeholder(name: &str, spec: Option<&str>, item: &str, values: &Placeholders<'_>, lang: Language) -> Option<Vec<Piece>> {
    let (fill, align, width) = spec.and_then(parse_format_spec).unwrap_or((' ', '<', 0));
    match name {
        "src" | "dst" => {
            let value = if name == "src" { values.src } else { values.dst };
            Some(vec![Piece::Text(pad(value, fill, align, width))])
        }
        "style" => Some(vec![Piece::Text(pad(lang.tr(values.style), fill, align, width))]),
        "count" => Some(vec![Piece::Text(pad(&values.count.map(|c| c.to_string()).unwrap_or_default(), fill, align, width))]),
        "item" => Some(vec![Piece::Text(pad(item, fill, align, width))]),
        name if name == "CellText" || name.starts_with("CellText[") => {
            let text = if name == "CellText" {
                values.cell_text.to_string()
            } else {
                slice_text(values.cell_text, name.strip_prefix("CellText[")?.strip_suffix(']')?)?
            };
            Some(vec![Piece::Text(pad(&text, fill, align, width))])
        }
        "A" | "B" => {
            let value = if name == "A" { values.a } else { values.b };
            if item == "forecolor" || item == "backcolor" {
                let hex = value.filter(|v| !v.is_empty());
                let palette = palette_for_hex(hex);
                let pad_n = width.saturating_sub(1);
                let (left, right) = match align {
                    '>' => (pad_n, 0),
                    '^' => (pad_n / 2, pad_n - pad_n / 2),
                    _ => (0, pad_n),
                };
                let square = Piece::Square { palette, hex: hex.map(str::to_string) };
                return Some(padded(square, fill, left, right));
            }
            Some(vec![Piece::Text(pad(&display_value(item, value, lang), fill, align, width))])
        }
        _ => None,
    }
}

/// Slices `text` for `{CellText[..]}`. Indexes are zero-based characters; both ends of a
/// `[start:end]` range are included, so `[0:7]` is the first 8 characters (the form the user's
/// templates use), `[0:]` runs to the end, `[:7]` starts at the first character and a negative
/// index counts from the end (`[-3:]` is the last three characters). A bare `[n]` is one
/// character. `None` leaves a malformed placeholder visible.
fn slice_text(text: &str, spec: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len() as i64;
    if n == 0 {
        return Some(String::new());
    }
    let index = |raw: &str| raw.trim().parse::<i64>().ok();
    let start_index = |raw: &str| -> Option<usize> {
        let v = index(raw)?;
        Some(if v < 0 { (n + v).max(0) } else { v.min(n) } as usize)
    };
    let end_exclusive = |raw: &str| -> Option<usize> {
        let v = index(raw)?;
        let at = if v < 0 { (n + v).max(0) } else { v.min(n - 1) } as usize;
        Some((at + 1).min(n as usize))
    };
    let (start, end) = match spec.split_once(':') {
        Some((a, b)) => {
            let start = if a.trim().is_empty() { 0 } else { start_index(a)? };
            let end = if b.trim().is_empty() { n as usize } else { end_exclusive(b)? };
            (start, end)
        }
        None => {
            let at = start_index(spec)?;
            if at >= n as usize {
                return Some(String::new());
            }
            (at, at + 1)
        }
    };
    if start >= end {
        return Some(String::new());
    }
    Some(chars[start..end].iter().collect())
}

/// A single square with optional padding spaces on either side.
fn padded(square: Piece, fill: char, left: usize, right: usize) -> Vec<Piece> {
    let mut out = Vec::new();
    if left > 0 {
        out.push(Piece::Text(std::iter::repeat_n(fill, left).collect()));
    }
    out.push(square);
    if right > 0 {
        out.push(Piece::Text(std::iter::repeat_n(fill, right).collect()));
    }
    out
}

/// The text substituted for `{A}` / `{B}` of a non-colour item.
fn display_value(item: &str, value: Option<&str>, lang: Language) -> String {
    let Some(value) = value else { return String::new() };
    match item {
        "modify" => {
            if value == "(empty)" {
                return lang.tr("(empty)").to_string();
            }
            let one_line = value.replace('\r', "").replace('\n', "↵").replace('\t', " ");
            clip(&one_line, 120)
        }
        "format" => style_value(lang, value),
        _ => clip(value, 120),
    }
}

/// Translates the known style values (booleans, alignments, underline/border styles, ...);
/// anything else (font names, sizes like `18pt`, number formats) is shown as it is.
fn style_value(lang: Language, value: &str) -> String {
    const KNOWN: [&str; 34] = [
        "Off",
        "On",
        "None",
        "Single",
        "Double",
        "Single Accounting",
        "Double Accounting",
        "Baseline",
        "Superscript",
        "Subscript",
        "General",
        "Left",
        "Center",
        "Right",
        "Fill",
        "Justify",
        "Center Across",
        "Distributed",
        "Top",
        "Bottom",
        "Vertical",
        "Thin",
        "Medium",
        "Thick",
        "Dashed",
        "Dotted",
        "Hair",
        "Medium Dashed",
        "Dash Dot",
        "Medium Dash Dot",
        "Dash Dot Dot",
        "Medium Dash Dot Dot",
        "Slant Dash Dot",
        "Automatic",
    ];
    if KNOWN.contains(&value) { lang.tr(value).to_string() } else { value.to_string() }
}

fn clip(value: &str, max: usize) -> String {
    let mut out: String = value.chars().take(max).collect();
    if value.chars().count() > max {
        out.push('…');
    }
    out
}

/// `[fill]align[width]`, as in the row formats.
fn parse_format_spec(spec: &str) -> Option<(char, char, usize)> {
    let chars: Vec<char> = spec.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let is_alignment = |c: char| matches!(c, '<' | '>' | '^');
    let mut fill = ' ';
    let mut align = '<';
    let mut rest = 0;
    if chars.len() >= 2 && is_alignment(chars[1]) {
        fill = chars[0];
        align = chars[1];
        rest = 2;
    } else if chars.first().is_some_and(|c| is_alignment(*c)) {
        align = chars[0];
        rest = 1;
    }
    let width: String = chars[rest..].iter().collect();
    if width.is_empty() {
        return Some((fill, align, 0));
    }
    if !width.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let width: usize = width.parse().ok()?;
    if width > 10_000 {
        return None;
    }
    Some((fill, align, width))
}

fn pad(value: &str, fill: char, align: char, width: usize) -> String {
    let length = value.chars().count();
    let Some(padding) = width.checked_sub(length) else { return value.to_string() };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &TemplateLine) -> String {
        line.iter()
            .map(|p| match p {
                Piece::Text(t) => t.clone(),
                Piece::Square { .. } => "■".to_string(),
            })
            .collect()
    }

    #[test]
    fn the_two_line_modify_template_repeats_the_cell_with_old_and_new() {
        let values = Placeholders { src: "A29", dst: "A29", a: Some("文本A"), b: Some("修改B"), ..Default::default() };
        let lines = format_template("{src}: {A:^5}\n{dst}: {B:<3}", "modify", &values, Language::En);
        assert_eq!(lines.len(), 2);
        assert_eq!(text(&lines[0]), "A29:  文本A ");
        assert_eq!(text(&lines[1]), "A29: 修改B");
    }

    #[test]
    fn format_template_pads_and_translates_the_style_name() {
        let values = Placeholders { src: "A29", dst: "A29", a: Some("18pt"), b: Some("19pt"), style: "Font Size", ..Default::default() };
        let default = default_template("format").unwrap();
        let lines = format_template(Language::Zh.tr(default), "format", &values, Language::Zh);
        assert_eq!(text(&lines[0]), "格式[字号]: 18pt -> 19pt");
        let values = Placeholders { a: Some("等线"), b: Some("宋体"), style: "Font", ..Default::default() };
        let lines = format_template(Language::Zh.tr(default), "format", &values, Language::Zh);
        assert_eq!(text(&lines[0]), "格式[字体]: 等线 -> 宋体");
    }

    #[test]
    fn colour_placeholders_become_the_nearest_palette_square() {
        let values = Placeholders { src: "A29", dst: "A29", a: None, b: Some("#FFC000"), ..Default::default() };
        let lines = format_template("{src}: ✔️前景颜色{A} -> {B}", "forecolor", &values, Language::Zh);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0][0], Piece::Text("A29: ✔前景颜色".into()));
        assert_eq!(lines[0][1], Piece::Square { palette: Palette::White, hex: None });
        assert_eq!(lines[0][2], Piece::Text(" -> ".into()));
        assert_eq!(lines[0][3], Piece::Square { palette: Palette::Orange, hex: Some("#FFC000".into()) });
    }

    #[test]
    fn palette_nearest_maps_common_colours() {
        for (hex, want) in [
            ("#FF0000", Palette::Red),
            ("#FFC000", Palette::Orange),
            ("#FFFF00", Palette::Yellow),
            ("#00B050", Palette::Green),
            ("#0070C0", Palette::Blue),
            ("#7030A0", Palette::Purple),
            ("#000000", Palette::Black),
            ("#FFFFFF", Palette::White),
            ("#843C0C", Palette::Brown),
        ] {
            assert_eq!(palette_for_hex(Some(hex)), want, "{hex}");
        }
        assert_eq!(palette_for_hex(None), Palette::White);
    }

    #[test]
    fn unknown_placeholders_stay_literal_and_escapes_work() {
        let values = Placeholders { src: "A1", dst: "A1", ..Default::default() };
        let lines = format_template("{src} {{x}} {nope} {B}", "clear", &values, Language::En);
        assert_eq!(text(&lines[0]), "A1 {x} {nope} ");
    }

    #[test]
    fn cell_text_slices_include_both_ends_and_padding_works_on_refs() {
        let values = Placeholders { src: "A1", dst: "D1", cell_text: "Hello World", ..Default::default() };
        let one = |fmt: &str| text(&format_template(fmt, "copy", &values, Language::En)[0]);
        assert_eq!(one("{CellText[0:7]}"), "Hello Wo", "[0:7] is the first 8 characters");
        assert_eq!(one("{CellText[0:4]}"), "Hello");
        assert_eq!(one("{CellText[2:5]}"), "llo ", "[2:5] includes indexes 2,3,4,5");
        assert_eq!(one("{CellText[2:6]}"), "llo W");
        assert_eq!(one("{CellText[:4]}"), "Hello");
        assert_eq!(one("{CellText[6:]}"), "World");
        assert_eq!(one("{CellText[-5:]}"), "World");
        assert_eq!(one("{CellText[0:100]}"), "Hello World");
        assert_eq!(one("{CellText}"), "Hello World");
        assert_eq!(one("{CellText[0:7]}..."), "Hello Wo...");
        assert_eq!(one("{CellText[bad]}"), "{CellText[bad]}", "a malformed slice stays visible");
        assert_eq!(one("{src:^8}"), "   A1   ", "src padding is centred in 8 characters");
        assert_eq!(one("{dst:^8}"), "   D1   ");
        assert_eq!(one("{CellText[0:1]:<5}"), "He   ", "a slice may be padded too");
    }

    #[test]
    fn the_copy_default_shows_source_and_destination_and_clear_belongs_to_delete() {
        let values = Placeholders { src: "A1:B3", dst: "D1:E3", cell_text: "Hello World", ..Default::default() };
        let lines = format_template(default_template("copy").unwrap(), "copy", &values, Language::En);
        assert_eq!(lines.len(), 2);
        assert_eq!(text(&lines[0]), "A1:B3: Copy");
        assert_eq!(text(&lines[1]), "D1:E3: Paste");
        let zh = format_template(Language::Zh.tr(default_template("copy").unwrap()), "copy", &values, Language::Zh);
        assert_eq!(text(&zh[0]), "A1:B3: 复制");
        assert_eq!(text(&zh[1]), "D1:E3: 粘贴");
        // With CellText in a custom template, "🖌️" style symbols lose only their variation selector.
        let lines = format_template("{src:^8}: 📄复制 {CellText[0:7]}...\n{dst:^8}: 📋粘贴", "copy", &values, Language::En);
        assert!(text(&lines[0]).starts_with(" A1:B3  : 📄复制 Hello Wo..."), "{:?}", text(&lines[0]));
        assert!(text(&lines[1]).ends_with(": 📋粘贴"));
    }
}
