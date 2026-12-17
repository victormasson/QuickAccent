//! The neon chip: a drifting field of pixel characters behind the selected
//! letter, in a halo of its own light.

use iced::advanced::widget::Tree;
use iced::advanced::{layout, mouse, renderer, Layout, Renderer as _, Widget};
use iced::{border, color, Border, Color, Element, Length, Rectangle, Renderer, Size, Theme, Vector};

use crate::config::NeonChoice;

/// 3×5 pixel characters, dimmest first (`.` `:` `-` `=` `+` `0` `8`); each
/// row is three bits.
const GLYPHS: [[u8; 5]; 7] = [
    [0, 0, 2, 0, 0],
    [0, 2, 0, 2, 0],
    [0, 0, 7, 0, 0],
    [0, 7, 0, 7, 0],
    [0, 2, 7, 2, 0],
    [7, 5, 5, 5, 7],
    [7, 5, 7, 5, 7],
];
/// One character and the gap to the next, in logical pixels.
const CELL: Size = Size::new(5.0, 7.0);
/// How far the light spills around the chip: short of the panel's edge, and of
/// the description, which iced's software renderer loses where the light moves.
const HALO: f32 = 8.0;

/// `content` on a neon chip, `time` seconds into the animation.
pub fn chip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    neon: NeonChoice,
    accent: Color,
    radius: f32,
    time: f32,
) -> Element<'a, Message> {
    Element::new(Chip { content: content.into(), neon, accent, radius, time })
}

struct Chip<'a, Message> {
    content: Element<'a, Message>,
    neon: NeonChoice,
    accent: Color,
    radius: f32,
    time: f32,
}

impl<Message> Widget<Message, Theme, Renderer> for Chip<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget().layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let tint = |x: f32| match self.neon {
            NeonChoice::Green => drifting_green(x, self.time),
            _ => self.accent,
        };
        let glow = tint(bounds.width / 2.0);
        // Its own layer, so the halo is not cut off by the chips drawn after it.
        renderer.with_layer(bounds.expand(HALO), |renderer| {
            let mut fill = |bounds, border, color: Color| {
                renderer.fill_quad(renderer::Quad { bounds, border, ..Default::default() }, color);
            };
            // Stacked quads: iced's software renderer smears a shadow when it
            // redraws only what changed.
            for spread in 1..=HALO as u8 {
                let spread = f32::from(spread);
                let border = border::rounded(self.radius + spread);
                let a = 0.16 * (1.0 - (spread - 1.0) / HALO).powi(2);
                fill(bounds.expand(spread), border, Color { a, ..glow });
            }
            fill(
                bounds,
                border::rounded(self.radius).width(1).color(mix(glow, Color::WHITE, 0.3)),
                mix(Color::BLACK, glow, 0.16),
            );
            for (x, y, light) in lit_pixels(bounds.size(), self.radius, self.time) {
                fill(
                    Rectangle { x: bounds.x + x, y: bounds.y + y, width: 1.0, height: 1.0 },
                    Border::default(),
                    Color { a: 0.3 + 0.7 * light, ..mix(tint(x), Color::WHITE, light * light * 0.6) },
                );
            }
            self.content
                .as_widget()
                .draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        });
    }
}

/// The lit pixels of a chip as (x, y, brightness 0–1).
fn lit_pixels(size: Size, radius: f32, time: f32) -> Vec<(f32, f32, f32)> {
    let (columns, rows) = ((size.width / CELL.width) as usize, (size.height / CELL.height) as usize);
    // Center the grid on the chip; the gap is after each character.
    let left = (size.width - columns as f32 * CELL.width + CELL.width - 3.0) / 2.0;
    let top = (size.height - rows as f32 * CELL.height + CELL.height - 5.0) / 2.0;
    let mut pixels = Vec::new();
    for (column, row) in (0..columns).flat_map(|c| (0..rows).map(move |r| (c, r))) {
        let (x, y) = (left + column as f32 * CELL.width, top + row as f32 * CELL.height);
        // From the chip's center: 0 to 1 at its edges.
        let off = Vector::new(
            ((x + 1.5) / size.width * 2.0 - 1.0).abs(),
            ((y + 2.5) / size.height * 2.0 - 1.0).abs(),
        );
        // Faint behind the letter, so it stays readable.
        let open = (off.x.hypot(off.y) * 1.4 - 0.4).clamp(0.12, 1.0);
        let light = wave(column as f32, row as f32, time) * open;
        let glyph = GLYPHS[((light * 7.0) as usize).min(6)];
        for (dy, bits) in glyph.into_iter().enumerate() {
            for dx in (0..3).filter(|dx| bits >> (2 - dx) & 1 == 1) {
                let (px, py) = (x + dx as f32, y + dy as f32);
                if in_rounded(px + 0.5, py + 0.5, size, radius) {
                    pixels.push((px, py, light));
                }
            }
        }
    }
    pixels
}

/// Two swells crossing, 0 to 1.
fn wave(column: f32, row: f32, time: f32) -> f32 {
    let a = (column * 0.55 + time * 1.7 + 1.3 * (row * 0.5 + time * 0.4).sin()).sin();
    let b = (row * 0.8 - time * 1.2 + (column * 0.35).sin()).sin();
    (0.55 + 0.3 * (a + b)).clamp(0.0, 1.0)
}

/// Whether a point is inside the chip's rounded corners, clear of its border.
fn in_rounded(x: f32, y: f32, size: Size, radius: f32) -> bool {
    let radius = radius.min(size.width.min(size.height) / 2.0);
    let dx = (x - size.width / 2.0).abs() - (size.width / 2.0 - radius);
    let dy = (y - size.height / 2.0).abs() - (size.height / 2.0 - radius);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) <= radius - 2.0
}

/// Mostly phosphor green, passing through teal to blue.
fn drifting_green(x: f32, time: f32) -> Color {
    let hue = (0.5 + 0.5 * (x * 0.05 - time * 0.7).sin()).powi(2) * 2.0;
    let (green, teal, blue) = (color!(0x29F26B), color!(0x1FD6DB), color!(0x4785FF));
    mix(mix(green, teal, hue.min(1.0)), blue, (hue - 1.0).max(0.0))
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_stay_in_the_chip_and_dim_behind_the_letter() {
        for size in [Size::new(44.0, 52.0), Size::new(120.0, 52.0), Size::new(2.0, 2.0)] {
            for radius in [0.0, 8.0, 16.0] {
                for time in [0.0, 1.5, 3600.0] {
                    for (x, y, light) in lit_pixels(size, radius, time) {
                        assert!(in_rounded(x + 0.5, y + 0.5, size, radius));
                        assert!((0.0..=1.0).contains(&light));
                        let behind = (x + 0.5 - size.width / 2.0).abs() < 4.0
                            && (y + 0.5 - size.height / 2.0).abs() < 4.0;
                        assert!(!behind || light < 0.2, "{size:?} {x} {y} {light}");
                    }
                }
            }
        }
        assert!(!in_rounded(1.0, 1.0, Size::new(44.0, 52.0), 8.0));
        assert!(!lit_pixels(Size::new(44.0, 52.0), 8.0, 0.0).is_empty());
    }
}
