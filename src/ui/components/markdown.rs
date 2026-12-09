//! Minimal markdown for chat answers: headings, bullets, code fences, `**bold**`, `*italic*`
//! and `` `code` ``. Anything unclosed stays literal.

use std::ops::Range;

use gpui::{
    FontStyle, FontWeight, HighlightStyle, IntoElement, ParentElement, SharedString, Styled,
    StyledText, div, px,
};

use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Bold,
    Italic,
    Code,
}

#[derive(Debug, PartialEq)]
enum Block {
    Heading(String),
    Bullet(usize, String),
    Para(String),
    Code(String),
}

fn blocks(src: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let mut para: Vec<&str> = Vec::new();
    let flush = |para: &mut Vec<&str>, out: &mut Vec<Block>| {
        if !para.is_empty() {
            out.push(Block::Para(para.join(" ")));
            para.clear();
        }
    };
    for line in src.lines() {
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(lines) => out.push(Block::Code(lines.join("\n"))),
                None => {
                    flush(&mut para, &mut out);
                    code = Some(Vec::new());
                }
            }
            continue;
        }
        if let Some(lines) = code.as_mut() {
            lines.push(line);
            continue;
        }
        let trimmed = line.trim_start();
        let indent = (line.len() - trimmed.len()) / 2;
        if trimmed.is_empty() {
            flush(&mut para, &mut out);
        } else if trimmed.starts_with('#') {
            flush(&mut para, &mut out);
            out.push(Block::Heading(
                trimmed.trim_start_matches('#').trim().into(),
            ));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush(&mut para, &mut out);
            out.push(Block::Bullet(indent, rest.into()));
        } else {
            para.push(trimmed);
        }
    }
    if let Some(lines) = code {
        out.push(Block::Code(lines.join("\n")));
    }
    flush(&mut para, &mut out);
    out
}

fn inline(src: &str) -> (String, Vec<(Range<usize>, Mark)>) {
    let mut text = String::new();
    let mut marks = Vec::new();
    let mut rest = src;
    while let Some(c) = rest.chars().next() {
        let found = [("**", Mark::Bold), ("*", Mark::Italic), ("`", Mark::Code)]
            .into_iter()
            .find_map(|(tok, mark)| {
                let body = rest.strip_prefix(tok)?;
                if body.starts_with(char::is_whitespace) {
                    return None;
                }
                let end = body
                    .match_indices(tok)
                    .map(|(e, _)| e)
                    .find(|&e| e > 0 && !body[..e].ends_with(char::is_whitespace))?;
                Some((tok.len(), end, mark))
            });
        match found {
            Some((tok, end, mark)) => {
                let body = &rest[tok..tok + end];
                let (inner, inner_marks) = if mark == Mark::Code {
                    (body.to_string(), Vec::new())
                } else {
                    inline(body)
                };
                let start = text.len();
                text.push_str(&inner);
                marks.push((start..text.len(), mark));
                marks.extend(
                    inner_marks
                        .into_iter()
                        .map(|(r, m)| (r.start + start..r.end + start, m)),
                );
                rest = &rest[tok + end + tok..];
            }
            None => {
                text.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    (text, marks)
}

fn styled(src: &str) -> StyledText {
    let (text, marks) = inline(src);
    let highlights = marks.into_iter().map(|(range, mark)| {
        let style = match mark {
            Mark::Bold => HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
            Mark::Italic => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            },
            Mark::Code => HighlightStyle {
                background_color: HighlightStyle::from(theme::bg_canvas()).color,
                ..HighlightStyle::from(theme::accent())
            },
        };
        (range, style)
    });
    StyledText::new(SharedString::from(text)).with_highlights(highlights)
}

pub fn markdown(src: &str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(blocks(src).into_iter().map(|b| {
            match b {
                Block::Heading(t) => div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(16.0))
                    .child(styled(&t))
                    .into_any_element(),
                Block::Para(t) => div().child(styled(&t)).into_any_element(),
                Block::Bullet(depth, t) => div()
                    .flex()
                    .gap(px(8.0))
                    .pl(px(8.0 + 16.0 * depth as f32))
                    .child(div().text_color(theme::text_muted()).child("•"))
                    .child(div().flex_1().child(styled(&t)))
                    .into_any_element(),
                Block::Code(t) => div()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(theme::bg_canvas())
                    .font_family(theme::FONT_MONO)
                    .text_size(px(12.0))
                    .text_color(theme::text_muted())
                    .child(t)
                    .into_any_element(),
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_marks_and_literals() {
        let (t, m) = inline("a **b** *c* `d` 2*3 *x");
        assert_eq!(t, "a b c d 2*3 *x");
        assert_eq!(inline("**a *b* c**").1.len(), 2);
        assert!(m.contains(&(2..3, Mark::Bold)) && m.contains(&(4..5, Mark::Italic)));
        assert!(m.contains(&(6..7, Mark::Code)));
    }

    #[test]
    fn block_kinds() {
        let b = blocks("# T\nline one\nline two\n\n- a\n  - b\n```\nx\n- y\n```\n- tail");
        assert_eq!(
            b,
            vec![
                Block::Heading("T".into()),
                Block::Para("line one line two".into()),
                Block::Bullet(0, "a".into()),
                Block::Bullet(1, "b".into()),
                Block::Code("x\n- y".into()),
                Block::Bullet(0, "tail".into()),
            ]
        );
    }
}
