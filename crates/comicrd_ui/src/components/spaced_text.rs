//! Text with letter spacing, which GPUI's own text does not have.
//!
//! The design tightens every heading by about 2.5% of its size. On a page
//! title that is a visibly narrower line, so headings are laid out here:
//! the line is shaped once by GPUI, then the glyphs are moved apart, wrapped
//! at spaces and cut off with an ellipsis.

use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

use gpui_kit::{
    App, AvailableSpace, Bounds, Element, ElementId, FontId, GlobalElementId, GlyphId,
    InspectorElementId, LayoutId, LineLayout, Pixels, SharedString, Size, Style, StyleRefinement,
    Styled, TextStyle, Window, point, px, size,
};

/// A paragraph with extra space after every character, or less when negative.
///
/// Size, weight, line height and colour come from the element around it or
/// from its own styling; [`crate::TypeStyle`] holds the design's roles. Text
/// runs left to right.
pub struct SpacedText {
    text: SharedString,
    spacing: Pixels,
    max_lines: usize,
    style: StyleRefinement,
}

impl SpacedText {
    pub fn new(text: impl Into<SharedString>, spacing: Pixels) -> Self {
        Self {
            text: text.into(),
            spacing,
            max_lines: usize::MAX,
            style: StyleRefinement::default(),
        }
    }

    /// Ends the text with an ellipsis when it needs more lines than this.
    pub fn max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = max_lines.max(1);
        self
    }
}

impl Styled for SpacedText {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// One glyph and where the text it draws starts.
#[derive(Clone, Copy)]
struct Glyph {
    font: FontId,
    id: GlyphId,
    emoji: bool,
    x: Pixels,
    y: Pixels,
}

/// The smallest piece a line can be cut into: the glyphs of one character.
struct Cluster {
    glyphs: Range<usize>,
    /// Where it starts, and how far the next one is from there.
    x: Pixels,
    advance: Pixels,
    space: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Line {
    clusters: Range<usize>,
    width: Pixels,
    ellipsis: bool,
}

/// A paragraph shaped as one line, with the spacing already added.
struct Shaped {
    glyphs: Vec<Glyph>,
    clusters: Vec<Cluster>,
    ellipsis: Vec<Glyph>,
    ellipsis_width: Pixels,
    font_size: Pixels,
    line_height: Pixels,
    /// From the top of a line to its baseline.
    baseline: Pixels,
}

impl Shaped {
    fn new(text: &str, spacing: Pixels, style: &TextStyle, window: &Window) -> Self {
        let rem = window.rem_size();
        let font_size = style.font_size.to_pixels(rem);
        let line_height = style.line_height_in_pixels(rem);
        let shape = |text: &str| -> Arc<LineLayout> {
            window
                .text_system()
                .layout_line(text, font_size, &[style.to_run(text.len())], None)
        };
        let line = shape(text);
        let (glyphs, clusters) = cluster(text, &line, spacing);
        let dots = shape("…");
        let (ellipsis, dot_clusters) = cluster("…", &dots, spacing);
        Self {
            glyphs,
            clusters,
            ellipsis,
            ellipsis_width: dot_clusters.iter().map(|cluster| cluster.advance).sum(),
            font_size,
            line_height,
            baseline: (line_height - line.ascent - line.descent) / 2. + line.ascent,
        }
    }

    fn lines(&self, width: Option<Pixels>, max_lines: usize) -> Vec<Line> {
        break_lines(&self.clusters, width, max_lines, self.ellipsis_width)
    }

    fn size(&self, width: Option<Pixels>, max_lines: usize) -> Size<Pixels> {
        let lines = self.lines(width, max_lines);
        let widest = lines
            .iter()
            .map(|line| line.width)
            .fold(px(0.), Pixels::max);
        size(widest.ceil(), self.line_height * lines.len() as f32)
    }
}

/// Groups the glyphs of a shaped line by the character they draw and adds
/// `spacing` after each.
fn cluster(text: &str, line: &LineLayout, spacing: Pixels) -> (Vec<Glyph>, Vec<Cluster>) {
    let mut glyphs = Vec::new();
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut last_index = None;
    for run in &line.runs {
        for glyph in run.glyphs.iter() {
            if last_index != Some(glyph.index) {
                last_index = Some(glyph.index);
                let x = glyph.position.x;
                if let Some(previous) = clusters.last_mut() {
                    previous.advance = x - previous.x + spacing;
                }
                clusters.push(Cluster {
                    glyphs: glyphs.len()..glyphs.len(),
                    x,
                    advance: line.width - x + spacing,
                    space: text[glyph.index..].starts_with(char::is_whitespace),
                });
            }
            glyphs.push(Glyph {
                font: run.font_id,
                id: glyph.id,
                emoji: glyph.is_emoji,
                x: glyph.position.x,
                y: glyph.position.y,
            });
            if let Some(cluster) = clusters.last_mut() {
                cluster.glyphs.end = glyphs.len();
            }
        }
    }
    (glyphs, clusters)
}

/// Fills lines of `width` word by word. A word longer than a line is split,
/// and when `max_lines` is not enough the last line is filled to the letter
/// and leaves room for the ellipsis.
fn break_lines(
    clusters: &[Cluster],
    width: Option<Pixels>,
    max_lines: usize,
    ellipsis_width: Pixels,
) -> Vec<Line> {
    let width_of = |range: Range<usize>| -> Pixels {
        clusters[range].iter().map(|cluster| cluster.advance).sum()
    };
    let limit = width.unwrap_or(px(f32::MAX));
    let mut lines = Vec::new();
    let mut start = 0;
    loop {
        // The longest run of characters that fits, spaces at its end aside.
        let mut used = px(0.);
        let mut end = start;
        let mut word_end = None;
        while let Some(cluster) = clusters.get(end) {
            if !cluster.space && end > start && used + cluster.advance > limit {
                break;
            }
            used += cluster.advance;
            end += 1;
            if cluster.space {
                word_end = Some(end);
            }
        }
        let rest = end < clusters.len();
        if rest && lines.len() + 1 == max_lines {
            let mut end = end;
            while end > start && width_of(start..end) + ellipsis_width > limit {
                end -= 1;
            }
            lines.push(Line {
                clusters: start..end,
                width: width_of(start..end) + ellipsis_width,
                ellipsis: true,
            });
            return lines;
        }
        let next = if rest { word_end.unwrap_or(end) } else { end };
        let mut visible = next;
        while visible > start && clusters[visible - 1].space {
            visible -= 1;
        }
        lines.push(Line {
            clusters: start..visible,
            width: width_of(start..visible),
            ellipsis: false,
        });
        if !rest {
            return lines;
        }
        start = next;
    }
}

/// What the layout pass leaves for painting.
#[derive(Clone, Default)]
pub struct SpacedTextState(Rc<RefCell<Option<Rc<Shaped>>>>);

impl Element for SpacedText {
    type RequestLayoutState = SpacedTextState;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        use gpui_kit::Refineable as _;

        let mut style = Style::default();
        style.refine(&self.style);
        let mut text_style = window.text_style();
        text_style.refine(&self.style.text);
        let text = self.text.replace(['\n', '\r'], " ");
        let shaped = Rc::new(Shaped::new(&text, self.spacing, &text_style, window));
        let state = SpacedTextState(Rc::new(RefCell::new(Some(shaped.clone()))));
        let max_lines = self.max_lines;
        let layout = window.request_measured_layout(style, move |known, available, _, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            shaped.size(width, max_lines)
        });
        (layout, state)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        let Some(shaped) = state.0.borrow_mut().take() else {
            return;
        };
        let color = self
            .style
            .text
            .color
            .unwrap_or_else(|| window.text_style().color);
        let mut draw = |glyph: &Glyph, x: Pixels, baseline: Pixels| {
            let origin = point(x, baseline + glyph.y);
            // A glyph that cannot be rasterised leaves a gap, not a crash.
            let _ = if glyph.emoji {
                window.paint_emoji(origin, glyph.font, glyph.id, shaped.font_size)
            } else {
                window.paint_glyph(origin, glyph.font, glyph.id, shaped.font_size, color)
            };
        };
        // The measured width was rounded up; a line that just fitted then
        // must not break differently now.
        let lines = shaped.lines(Some(bounds.size.width), self.max_lines);
        for (row, line) in lines.iter().enumerate() {
            let baseline = bounds.top() + shaped.line_height * row as f32 + shaped.baseline;
            let mut x = bounds.left();
            for cluster in &shaped.clusters[line.clusters.clone()] {
                for glyph in &shaped.glyphs[cluster.glyphs.clone()] {
                    draw(glyph, x + glyph.x - cluster.x, baseline);
                }
                x += cluster.advance;
            }
            if line.ellipsis {
                for glyph in &shaped.ellipsis {
                    draw(glyph, x + glyph.x, baseline);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Characters 10 px wide.
    fn clusters(text: &str) -> Vec<Cluster> {
        text.chars()
            .enumerate()
            .map(|(ix, char)| Cluster {
                glyphs: ix..ix + 1,
                x: px(ix as f32 * 10.),
                advance: px(10.),
                space: char == ' ',
            })
            .collect()
    }

    fn broken(text: &str, width: f32, max_lines: usize) -> Vec<(String, bool)> {
        let clusters = clusters(text);
        break_lines(&clusters, Some(px(width)), max_lines, px(10.))
            .into_iter()
            .map(|line| (text[line.clusters].to_string(), line.ellipsis))
            .collect()
    }

    fn line(text: &str) -> (String, bool) {
        (text.to_string(), false)
    }

    #[test]
    fn lines_break_at_spaces() {
        assert_eq!(broken("one two", 200., 9), [line("one two")]);
        assert_eq!(broken("one two", 50., 9), [line("one"), line("two")]);
        // The space after a word that just fits does not push it down.
        assert_eq!(broken("one two", 30., 9), [line("one"), line("two")]);
    }

    #[test]
    fn a_word_longer_than_the_line_is_split() {
        assert_eq!(
            broken("abcdefgh", 30., 9),
            [line("abc"), line("def"), line("gh")]
        );
    }

    #[test]
    fn too_many_lines_end_in_an_ellipsis() {
        assert_eq!(
            broken("one two three", 60., 2),
            [line("one"), ("two t".to_string(), true)]
        );
        assert_eq!(broken("one two", 70., 1), [line("one two")]);
        assert_eq!(broken("one two", 60., 1), [("one t".to_string(), true)]);
    }

    #[test]
    fn no_width_and_no_text_are_both_one_line() {
        let clusters = clusters("a b c");
        assert_eq!(break_lines(&clusters, None, 9, px(10.)).len(), 1);
        assert_eq!(break_lines(&[], Some(px(10.)), 9, px(10.)).len(), 1);
    }
}
