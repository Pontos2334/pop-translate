//! Lightweight CommonMark + GFM Markdown parser and CPUI renderer.

use cpui::{Color, FontWeight, IconName, Ui};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Copy)]
pub struct MarkdownStyle {
    pub ink: Color,
    pub ink_soft: Color,
    pub muted: Color,
    pub surface: Color,
    pub source_bg: Color,
    pub chrome: Color,
    pub line: Color,
    pub line_soft: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_line: Color,
    pub font_size: f32,
    pub line_height: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownAction {
    OpenUrl(String),
    CopyCode(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InlineRun {
    text: String,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Block {
    Heading {
        level: u8,
        runs: Vec<InlineRun>,
    },
    Paragraph(Vec<InlineRun>),
    Code {
        lang: String,
        code: String,
    },
    Quote(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    Table {
        headers: Vec<Vec<InlineRun>>,
        rows: Vec<Vec<Vec<InlineRun>>>,
    },
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ListItem {
    checked: Option<bool>,
    blocks: Vec<Block>,
}

#[derive(Default)]
pub struct MarkdownDoc {
    source: String,
    blocks: Vec<Block>,
}

impl MarkdownDoc {
    pub fn sync(&mut self, text: &str) {
        if self.source == text {
            return;
        }
        self.source.clear();
        self.source.push_str(text);
        self.blocks = parse_markdown(text);
    }

    pub fn clear(&mut self) {
        self.source.clear();
        self.blocks.clear();
    }

    pub fn render(&self, ui: &mut Ui<'_>, style: MarkdownStyle) -> Option<MarkdownAction> {
        let mut action = None;
        ui.column().w_fill().gap(11).children(|ui| {
            render_blocks(ui, &self.blocks, style, &mut action);
        });
        action
    }
}

#[derive(Default)]
struct InlineState {
    bold: u32,
    italic: u32,
    strike: u32,
    link: Option<String>,
}

impl InlineState {
    fn push_text(&self, runs: &mut Vec<InlineRun>, text: &str, code: bool) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = runs.last_mut()
            && last.bold == (self.bold > 0)
            && last.italic == (self.italic > 0)
            && last.strike == (self.strike > 0)
            && last.code == code
            && last.link == self.link
            && !code
        {
            last.text.push_str(text);
            return;
        }
        runs.push(InlineRun {
            text: text.to_owned(),
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: self.link.clone(),
        });
    }
}

enum Container {
    Root(Vec<Block>),
    BlockQuote(Vec<Block>),
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    ListItem {
        checked: Option<bool>,
        blocks: Vec<Block>,
        pending_runs: Vec<InlineRun>,
    },
    Heading {
        level: u8,
        runs: Vec<InlineRun>,
    },
    Paragraph(Vec<InlineRun>),
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<Vec<InlineRun>>,
        rows: Vec<Vec<Vec<InlineRun>>>,
        in_head: bool,
        current_row: Vec<Vec<InlineRun>>,
        current_cell: Option<Vec<InlineRun>>,
    },
}

fn push_block(stack: &mut [Container], block: Block) {
    for frame in stack.iter_mut().rev() {
        match frame {
            Container::Root(blocks) | Container::BlockQuote(blocks) => {
                blocks.push(block);
                return;
            }
            Container::ListItem {
                blocks,
                pending_runs,
                ..
            } => {
                if !pending_runs.is_empty() {
                    blocks.push(Block::Paragraph(std::mem::take(pending_runs)));
                }
                blocks.push(block);
                return;
            }
            _ => {}
        }
    }
}

fn active_runs(stack: &mut [Container]) -> Option<&mut Vec<InlineRun>> {
    for frame in stack.iter_mut().rev() {
        match frame {
            Container::Heading { runs, .. } | Container::Paragraph(runs) => return Some(runs),
            Container::Table {
                current_cell: Some(runs),
                ..
            } => return Some(runs),
            Container::ListItem { pending_runs, .. } => return Some(pending_runs),
            Container::CodeBlock { .. } => return None,
            _ => {}
        }
    }
    None
}

fn parse_markdown(input: &str) -> Vec<Block> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(input, options);
    let mut stack = vec![Container::Root(Vec::new())];
    let mut inline = InlineState::default();

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => stack.push(Container::Paragraph(Vec::new())),
                Tag::Heading { level, .. } => {
                    let lvl = match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        HeadingLevel::H4 => 4,
                        HeadingLevel::H5 => 5,
                        HeadingLevel::H6 => 6,
                    };
                    stack.push(Container::Heading {
                        level: lvl,
                        runs: Vec::new(),
                    });
                }
                Tag::BlockQuote(_) => stack.push(Container::BlockQuote(Vec::new())),
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_owned(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    stack.push(Container::CodeBlock {
                        lang,
                        code: String::new(),
                    });
                }
                Tag::List(start) => stack.push(Container::List {
                    start,
                    items: Vec::new(),
                }),
                Tag::Item => stack.push(Container::ListItem {
                    checked: None,
                    blocks: Vec::new(),
                    pending_runs: Vec::new(),
                }),
                Tag::Table(_) => stack.push(Container::Table {
                    headers: Vec::new(),
                    rows: Vec::new(),
                    in_head: false,
                    current_row: Vec::new(),
                    current_cell: None,
                }),
                Tag::TableHead => {
                    if let Some(Container::Table {
                        in_head,
                        current_row,
                        ..
                    }) = stack.last_mut()
                    {
                        *in_head = true;
                        current_row.clear();
                    }
                }
                Tag::TableRow => {
                    if let Some(Container::Table { current_row, .. }) = stack.last_mut() {
                        current_row.clear();
                    }
                }
                Tag::TableCell => {
                    if let Some(Container::Table { current_cell, .. }) = stack.last_mut() {
                        *current_cell = Some(Vec::new());
                    }
                }
                Tag::Strong => inline.bold += 1,
                Tag::Emphasis => inline.italic += 1,
                Tag::Strikethrough => inline.strike += 1,
                Tag::Link { dest_url, .. } => {
                    let url = dest_url.trim();
                    if !url.is_empty() {
                        inline.link = Some(url.to_owned());
                    }
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    if let Some(Container::Paragraph(runs)) = stack.pop()
                        && !runs.is_empty()
                    {
                        push_block(&mut stack, Block::Paragraph(runs));
                    }
                }
                TagEnd::Heading(_) => {
                    if let Some(Container::Heading { level, runs }) = stack.pop()
                        && !runs.is_empty()
                    {
                        push_block(&mut stack, Block::Heading { level, runs });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    if let Some(Container::BlockQuote(blocks)) = stack.pop()
                        && !blocks.is_empty()
                    {
                        push_block(&mut stack, Block::Quote(blocks));
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some(Container::CodeBlock { lang, mut code }) = stack.pop() {
                        while code.ends_with('\n') {
                            code.pop();
                        }
                        push_block(&mut stack, Block::Code { lang, code });
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Container::List { start, items }) = stack.pop()
                        && !items.is_empty()
                    {
                        push_block(&mut stack, Block::List { start, items });
                    }
                }
                TagEnd::Item => {
                    if let Some(Container::ListItem {
                        checked,
                        mut blocks,
                        pending_runs,
                    }) = stack.pop()
                    {
                        if !pending_runs.is_empty() {
                            blocks.push(Block::Paragraph(pending_runs));
                        }
                        if let Some(Container::List { items, .. }) = stack.last_mut() {
                            items.push(ListItem { checked, blocks });
                        } else {
                            for b in blocks {
                                push_block(&mut stack, b);
                            }
                        }
                    }
                }
                TagEnd::TableCell => {
                    if let Some(Container::Table {
                        current_row,
                        current_cell,
                        ..
                    }) = stack.last_mut()
                        && let Some(cell) = current_cell.take()
                    {
                        current_row.push(cell);
                    }
                }
                TagEnd::TableHead => {
                    if let Some(Container::Table {
                        headers,
                        in_head,
                        current_row,
                        ..
                    }) = stack.last_mut()
                    {
                        *headers = std::mem::take(current_row);
                        *in_head = false;
                    }
                }
                TagEnd::TableRow => {
                    if let Some(Container::Table {
                        headers,
                        rows,
                        in_head,
                        current_row,
                        ..
                    }) = stack.last_mut()
                    {
                        let row = std::mem::take(current_row);
                        if !row.is_empty() {
                            if *in_head {
                                *headers = row;
                            } else {
                                rows.push(row);
                            }
                        }
                    }
                }
                TagEnd::Table => {
                    if let Some(Container::Table { headers, rows, .. }) = stack.pop()
                        && (!headers.is_empty() || !rows.is_empty())
                    {
                        push_block(&mut stack, Block::Table { headers, rows });
                    }
                }
                TagEnd::Strong => inline.bold = inline.bold.saturating_sub(1),
                TagEnd::Emphasis => inline.italic = inline.italic.saturating_sub(1),
                TagEnd::Strikethrough => inline.strike = inline.strike.saturating_sub(1),
                TagEnd::Link => inline.link = None,
                _ => {}
            },
            Event::Text(text) => {
                if let Some(Container::CodeBlock { code, .. }) = stack.last_mut() {
                    code.push_str(&text);
                } else if let Some(runs) = active_runs(&mut stack) {
                    inline.push_text(runs, &text, false);
                }
            }
            Event::Code(text) => {
                if let Some(runs) = active_runs(&mut stack) {
                    inline.push_text(runs, &text, true);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(Container::CodeBlock { code, .. }) = stack.last_mut() {
                    code.push('\n');
                } else if let Some(runs) = active_runs(&mut stack) {
                    inline.push_text(runs, "\n", false);
                }
            }
            Event::Rule => push_block(&mut stack, Block::Rule),
            Event::TaskListMarker(checked) => {
                for frame in stack.iter_mut().rev() {
                    if let Container::ListItem { checked: slot, .. } = frame {
                        *slot = Some(checked);
                        break;
                    }
                }
            }
            Event::Html(text) | Event::InlineHtml(text) => {
                if let Some(runs) = active_runs(&mut stack) {
                    inline.push_text(runs, &text, false);
                }
            }
            _ => {}
        }
    }

    // Flush any unclosed streaming blocks (e.g., an in-progress fenced code block).
    while stack.len() > 1 {
        match stack.pop() {
            Some(Container::Paragraph(runs)) if !runs.is_empty() => {
                push_block(&mut stack, Block::Paragraph(runs));
            }
            Some(Container::Heading { level, runs }) if !runs.is_empty() => {
                push_block(&mut stack, Block::Heading { level, runs });
            }
            Some(Container::CodeBlock { lang, mut code }) => {
                while code.ends_with('\n') {
                    code.pop();
                }
                push_block(&mut stack, Block::Code { lang, code });
            }
            Some(Container::BlockQuote(blocks)) if !blocks.is_empty() => {
                push_block(&mut stack, Block::Quote(blocks));
            }
            Some(Container::ListItem {
                checked,
                mut blocks,
                pending_runs,
            }) => {
                if !pending_runs.is_empty() {
                    blocks.push(Block::Paragraph(pending_runs));
                }
                if let Some(Container::List { items, .. }) = stack.last_mut() {
                    items.push(ListItem { checked, blocks });
                } else {
                    for b in blocks {
                        push_block(&mut stack, b);
                    }
                }
            }
            Some(Container::List { start, items }) if !items.is_empty() => {
                push_block(&mut stack, Block::List { start, items });
            }
            Some(Container::Table { headers, rows, .. })
                if !headers.is_empty() || !rows.is_empty() =>
            {
                push_block(&mut stack, Block::Table { headers, rows });
            }
            _ => {}
        }
    }

    match stack.pop() {
        Some(Container::Root(blocks)) => blocks,
        _ => Vec::new(),
    }
}

fn render_blocks(
    ui: &mut Ui<'_>,
    blocks: &[Block],
    style: MarkdownStyle,
    action: &mut Option<MarkdownAction>,
) {
    for (idx, block) in blocks.iter().enumerate() {
        ui.key(idx, |ui| match block {
            Block::Heading { level, runs } => {
                let (size, lh, top_pad) = match level {
                    1 => (style.font_size + 5.0, style.line_height + 4.0, 8.0),
                    2 => (style.font_size + 3.0, style.line_height + 2.0, 6.0),
                    3 => (style.font_size + 1.5, style.line_height, 4.0),
                    _ => (style.font_size, style.line_height - 2.0, 2.0),
                };
                ui.column()
                    .w_fill()
                    .gap(if *level == 1 { 6 } else { 0 })
                    .when(idx > 0, |c| c.pt(top_pad))
                    .children(|ui| {
                        render_runs(ui, runs, style, size, lh, style.ink, true, action);
                        if *level == 1 {
                            ui.row().w_fill().h(1).bg(style.line_soft);
                        }
                    });
            }
            Block::Paragraph(runs) => {
                render_runs(
                    ui,
                    runs,
                    style,
                    style.font_size,
                    style.line_height,
                    style.ink,
                    false,
                    action,
                );
            }
            Block::Code { lang, code } => {
                let code_size = (style.font_size - 2.0).max(12.0);
                let code_lh = (style.line_height - 6.0).max(20.0);
                ui.column()
                    .w_fill()
                    .p(1)
                    .rounded(11)
                    .bg(style.source_bg)
                    .border(1, style.line)
                    .shadow(6, 1.5, style.ink.alpha(0.035))
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .px(12)
                            .py(6)
                            .rounded_t(10)
                            .bg(style.chrome)
                            .gap(6)
                            .children(|ui| {
                                ui.icon(IconName::Code).size(12.5).text_color(style.muted);
                                ui.text(if lang.is_empty() {
                                    "code"
                                } else {
                                    lang.as_str()
                                })
                                .mono()
                                .text_size(11.5)
                                .font_semibold()
                                .text_color(style.muted);
                                ui.spacer();
                                let (_, copy_btn) = ui
                                    .row()
                                    .center()
                                    .h(22)
                                    .px(8)
                                    .gap(4)
                                    .rounded(6)
                                    .bg(style.surface)
                                    .border(1, style.line)
                                    .hover(|s| s.bg(style.source_bg).border(1, style.accent_line))
                                    .children_with_response(|ui| {
                                        ui.icon(IconName::Copy)
                                            .size(11.5)
                                            .text_color(style.ink_soft);
                                        ui.text("复制")
                                            .text_size(11.5)
                                            .font_medium()
                                            .text_color(style.ink_soft);
                                    });
                                if copy_btn.hovered() {
                                    ui.set_cursor(cpui::CursorIcon::Pointer);
                                }
                                if copy_btn.clicked() {
                                    *action = Some(MarkdownAction::CopyCode(code.clone()));
                                }
                            });
                        ui.row().w_fill().h(1).bg(style.line_soft);
                        ui.column().w_fill().px(14).py(11).children(|ui| {
                            ui.text(code)
                                .mono()
                                .text_size(code_size)
                                .line_height(code_lh)
                                .text_color(style.ink)
                                .selectable()
                                .w_fill();
                        });
                    });
            }
            Block::Quote(children) => {
                let quoted = MarkdownStyle {
                    ink: style.ink_soft,
                    ..style
                };
                ui.row()
                    .w_fill()
                    .items_stretch()
                    .gap(12)
                    .px(12)
                    .py(9)
                    .rounded(9)
                    .bg(style.source_bg)
                    .border(1, style.line_soft)
                    .children(|ui| {
                        ui.column()
                            .w(3)
                            .h_fill()
                            .rounded(2)
                            .bg(style.accent.alpha(0.68));
                        ui.column().w_fill().gap(6).children(|ui| {
                            render_blocks(ui, children, quoted, action);
                        });
                    });
            }
            Block::List { start, items } => {
                ui.column().w_fill().gap(7).children(|ui| {
                    for (item_idx, item) in items.iter().enumerate() {
                        ui.key(item_idx, |ui| {
                            let (marker, marker_color) = if let Some(checked) = item.checked {
                                (
                                    if checked { "☑".into() } else { "☐".into() },
                                    if checked { style.accent } else { style.muted },
                                )
                            } else if let Some(first) = start {
                                (format!("{}.", first + item_idx as u64), style.muted)
                            } else {
                                ("•".into(), style.accent.alpha(0.75))
                            };
                            ui.row().w_fill().items_start().gap(8).children(|ui| {
                                ui.text(marker)
                                    .text_size(style.font_size)
                                    .line_height(style.line_height)
                                    .font_semibold()
                                    .text_color(marker_color)
                                    .w(18);
                                ui.column().w_fill().gap(6).children(|ui| {
                                    render_blocks(ui, &item.blocks, style, action);
                                });
                            });
                        });
                    }
                });
            }
            Block::Table { headers, rows } => {
                let cols = headers
                    .len()
                    .max(rows.iter().map(Vec::len).max().unwrap_or(0))
                    .max(1);
                ui.column()
                    .w_fill()
                    .p(1)
                    .rounded(10)
                    .border(1, style.line)
                    .bg(style.surface)
                    .shadow(5, 1.5, style.ink.alpha(0.03))
                    .children(|ui| {
                        if !headers.is_empty() {
                            ui.row()
                                .w_fill()
                                .items_stretch()
                                .rounded_t(9)
                                .bg(style.chrome)
                                .px(11)
                                .py(8)
                                .gap(12)
                                .children(|ui| {
                                    for c in 0..cols {
                                        ui.column().w_fill().children(|ui| {
                                            if let Some(runs) = headers.get(c) {
                                                render_runs(
                                                    ui,
                                                    runs,
                                                    style,
                                                    style.font_size - 1.5,
                                                    style.line_height - 4.0,
                                                    style.ink,
                                                    true,
                                                    action,
                                                );
                                            }
                                        });
                                    }
                                });
                            ui.row().w_fill().h(1).bg(style.line);
                        }
                        for (r_idx, row) in rows.iter().enumerate() {
                            if r_idx > 0 {
                                ui.row().w_fill().h(1).bg(style.line_soft);
                            }
                            ui.row()
                                .w_fill()
                                .items_stretch()
                                .when(r_idx % 2 == 1, |r| r.bg(style.source_bg))
                                .px(11)
                                .py(8)
                                .gap(12)
                                .children(|ui| {
                                    for c in 0..cols {
                                        ui.column().w_fill().children(|ui| {
                                            if let Some(runs) = row.get(c) {
                                                render_runs(
                                                    ui,
                                                    runs,
                                                    style,
                                                    style.font_size - 1.0,
                                                    style.line_height - 4.0,
                                                    style.ink,
                                                    false,
                                                    action,
                                                );
                                            }
                                        });
                                    }
                                });
                        }
                    });
            }
            Block::Rule => {
                ui.row().w_fill().py(6).children(|ui| {
                    ui.row().w_fill().h(1).bg(style.line_soft);
                });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_runs(
    ui: &mut Ui<'_>,
    runs: &[InlineRun],
    style: MarkdownStyle,
    font_size: f32,
    line_height: f32,
    color: Color,
    heading: bool,
    action: &mut Option<MarkdownAction>,
) {
    if runs.is_empty() {
        return;
    }
    let clicked = ui
        .rich_text(|t| {
            for run in runs {
                if let Some(url) = &run.link {
                    let mut span = t.link(&run.text, url.clone());
                    if heading || run.bold {
                        span = span.font_bold();
                    }
                    if run.italic {
                        span = span.italic();
                    }
                    if run.strike {
                        span = span.line_through();
                    }
                    if run.code {
                        let _ = span.mono().bg(style.accent_soft);
                    }
                } else if run.code {
                    let mut span = t
                        .code(&run.text)
                        .text_color(style.accent)
                        .bg(style.accent_soft)
                        .font_weight(if heading || run.bold {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        });
                    if run.italic {
                        span = span.italic();
                    }
                    if run.strike {
                        let _ = span.line_through();
                    }
                } else {
                    let mut span = t.text(&run.text);
                    if heading || run.bold {
                        span = span.font_bold();
                    }
                    if run.italic {
                        span = span.italic();
                    }
                    if run.strike {
                        let _ = span.line_through();
                    }
                }
            }
        })
        .text_size(font_size)
        .line_height(line_height)
        .text_color(color)
        .selectable()
        .w_fill()
        .clicked_key();
    if let Some(url) = clicked {
        *action = Some(MarkdownAction::OpenUrl(url));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_inline_styles_code_lists_and_tables() {
        let md = "\
# 标题

正文 **加粗** *斜体* `code` [链接](https://example.com)

> 引用段落

- 第一项
- 第二项

```rust
fn main() {}
```

| A | B |
|---|---|
| 1 | 2 |
";
        let blocks = parse_markdown(md);
        assert!(matches!(blocks[0], Block::Heading { level: 1, .. }));
        assert!(matches!(blocks[1], Block::Paragraph(_)));
        assert!(matches!(blocks[2], Block::Quote(_)));
        assert!(matches!(
            blocks[3],
            Block::List {
                start: None,
                ref items
            } if items.len() == 2
        ));
        assert!(matches!(
            blocks[4],
            Block::Code {
                ref lang,
                ref code
            } if lang == "rust" && code == "fn main() {}"
        ));
        assert!(matches!(
            blocks[5],
            Block::Table {
                ref headers,
                ref rows
            } if headers.len() == 2 && rows.len() == 1
        ));
    }
}
