use iced::futures::SinkExt;
use iced::widget::{checkbox, column, container, pick_list, row, scrollable, slider, text};
use iced::widget::{column as column_of, row as row_of};

use crate::config::{ActivationKey, NeonChoice, StyleChoice, ThemeChoice};
use iced::window;
use iced::{Color, Element, Length, Subscription, Task, Theme};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::state_machine::GrabEvent;

static GRAB_RX: OnceLock<Arc<Mutex<Option<UnboundedReceiver<GrabEvent>>>>> = OnceLock::new();

/// Requests from native UI (the status-bar menu) into the iced app.
#[derive(Debug, Clone, Copy)]
pub enum UiEvent {
    OpenSettings,
    Quit,
}

struct UiChannel {
    tx: UnboundedSender<UiEvent>,
    rx: Mutex<Option<UnboundedReceiver<UiEvent>>>,
}

fn ui_channel() -> &'static UiChannel {
    static CHANNEL: OnceLock<UiChannel> = OnceLock::new();
    CHANNEL.get_or_init(|| {
        let (tx, rx) = unbounded_channel();
        UiChannel {
            tx,
            rx: Mutex::new(Some(rx)),
        }
    })
}

/// Hand a native UI event to the app. Safe from any thread, before or after
/// the app is running.
pub fn request(event: UiEvent) {
    let _ = ui_channel().tx.send(event);
}

const SETTINGS_COLUMNS: usize = 3;

const TEXT_SIZE: f32 = 28.0;
const CELL_PADDING: f32 = 14.0;
const CELL_SPACING: f32 = 4.0;
// Outer padding (20px) plus a little spare room for rounding.
const PADDING: f32 = 28.0;
const PICKER_ROW_HEIGHT: f32 = 70.0;
const PAGE_COUNTER_WIDTH: f32 = 80.0;
/// Height of one more chip row in the grid (chip + spacing).
const GRID_ROW_STEP: f32 = 56.0;
const DESCRIPTION_SIZE: f32 = 12.0;
const DESCRIPTION_SPACING: f32 = 6.0;
const DESCRIPTION_MAX_WIDTH: f32 = 640.0;

fn character_description(variant: &str) -> String {
    variant.chars().map(|ch| {
        let name = unicode_names2::name(ch)
            .map(|name| name.to_string())
            .unwrap_or_else(|| "UNNAMED CHARACTER".into());
        format!("(U+{:04X}) {name}", ch as u32)
    }).collect::<Vec<_>>().join(" · ")
}

fn description_bounds(description: &str, width: f32) -> iced::Size {
    use iced::advanced::{graphics::text::Paragraph, text::{Paragraph as _, Text}};
    Paragraph::with_text(Text {
        content: description,
        bounds: iced::Size::new(width, f32::INFINITY),
        size: DESCRIPTION_SIZE.into(),
        line_height: Default::default(),
        font: iced::Font::DEFAULT,
        horizontal_alignment: iced::alignment::Horizontal::Center,
        vertical_alignment: iced::alignment::Vertical::Center,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::Word,
    }).min_bounds()
}

/// Logical overlay size and the description height inside it.
fn overlay_size_for(
    variants: &[String],
    items_per_page: usize,
    show_unicode_description: bool,
    grid: bool,
) -> (iced::Size, f32) {
    let (picker_width, picker_height) = if grid {
        let cols = crate::state_machine::grid_columns(variants.len(), items_per_page);
        let rows = variants.len().div_ceil(cols).max(1);
        (
            PADDING + cols as f32 * (grid_cell_width(variants) + CELL_SPACING),
            PICKER_ROW_HEIGHT + (rows - 1) as f32 * GRID_ROW_STEP,
        )
    } else {
        (window_width_for(variants, items_per_page), PICKER_ROW_HEIGHT)
    };
    if !show_unicode_description {
        return (iced::Size::new(picker_width, picker_height), 0.0);
    }
    let descriptions: Vec<_> = variants.iter().map(|v| character_description(v)).collect();
    let longest = descriptions.iter()
        .map(|d| description_bounds(d, f32::INFINITY).width.ceil() + PADDING)
        .fold(PADDING, f32::max);
    let width = picker_width.max(longest.min(DESCRIPTION_MAX_WIDTH));
    // Reserve the tallest wrapped description across every page, not just the selection.
    let description_height = descriptions.iter()
        .map(|d| description_bounds(d, width - 20.0).height.ceil())
        .fold(0.0, f32::max);
    (
        iced::Size::new(width, picker_height + DESCRIPTION_SPACING + description_height),
        description_height,
    )
}

fn window_width_for(variants: &[String], items_per_page: usize) -> f32 {
    if items_per_page == 0 {
        return row_width_for(variants);
    }
    // Reserve the widest page once, so cycling does not move or resize the picker.
    let width = variants
        .chunks(items_per_page)
        .map(row_width_for)
        .fold(PADDING, f32::max);
    width
        + if variants.len() > items_per_page {
            PAGE_COUNTER_WIDTH
        } else {
            0.0
        }
}

fn page_range(count: usize, selected_index: usize, items_per_page: usize) -> std::ops::Range<usize> {
    if items_per_page == 0 {
        return 0..count;
    }
    let start = selected_index / items_per_page * items_per_page;
    start..start + (count - start).min(items_per_page)
}

fn row_width_for(variants: &[String]) -> f32 {
    PADDING
        + variants
            .iter()
            .map(|variant| cell_width(variant) + CELL_SPACING)
            .sum::<f32>()
}

/// One width for every grid cell, so columns line up.
fn grid_cell_width(variants: &[String]) -> f32 {
    variants.iter().map(|v| cell_width(v)).fold(0.0, f32::max)
}

fn cell_width(variant: &str) -> f32 {
    use iced::advanced::{
        graphics::text::Paragraph,
        text::{Paragraph as _, Text},
    };

    let content = variant_label(variant);
    let paragraph = Paragraph::with_text(Text {
        content: &content,
        bounds: iced::Size::INFINITY,
        size: TEXT_SIZE.into(),
        line_height: Default::default(),
        font: iced::Font::DEFAULT,
        horizontal_alignment: iced::alignment::Horizontal::Left,
        vertical_alignment: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    });
    paragraph.min_bounds().width.ceil() + 2.0 * CELL_PADDING
}

fn variant_label(ch: &str) -> String {
    // Display-only bases make combining marks visible. LRM prevents iced's
    // shrink-width labels from clipping RTL glyphs at the far edge.
    let base = if matches!(
        ch.chars().next(),
        Some(
            '\u{0300}'..='\u{036f}'
            | '\u{05b0}'..='\u{05bd}'
            | '\u{05bf}'
            | '\u{05c1}'
            | '\u{05c2}'
            | '\u{05c7}',
        )
    ) {
        "◌"
    } else {
        ""
    };
    format!("\u{200e}{base}{ch}")
}

/// Frame rect of the window being typed in, in the window system's own
/// coordinates (X11 pixels on Linux, screen points on macOS), refreshed before
/// opening the overlay — the overlay opens centered on it (i.e. on the
/// monitor in use). `scale` is how many of those units one overlay logical
/// pixel spans (>1 on a scaled XWayland monitor); the window is sized in
/// those units and drawn at that scale so it looks the same everywhere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
}

/// None = center on the primary monitor.
static OVERLAY_ANCHOR: Mutex<Option<Anchor>> = Mutex::new(None);

pub fn set_overlay_placement(anchor: Option<Anchor>) {
    *OVERLAY_ANCHOR.lock().unwrap() = anchor;
}

/// Unscaled anchor (x, y, w, h) — macOS.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn set_overlay_anchor(anchor: Option<(f32, f32, f32, f32)>) {
    set_overlay_placement(
        anchor.map(|(x, y, width, height)| Anchor { x, y, width, height, scale: 1.0 }),
    );
}

fn overlay_anchor() -> Option<Anchor> {
    *OVERLAY_ANCHOR.lock().unwrap()
}

/// Window size in window-system units for a `size` logical overlay.
fn overlay_size(size: iced::Size, scale: f32) -> iced::Size {
    size * scale
}

fn overlay_position(size: iced::Size) -> window::Position {
    match overlay_anchor() {
        Some(a) => {
            let size = overlay_size(size, a.scale);
            window::Position::Specific(iced::Point::new(
                a.x + (a.width - size.width) / 2.0,
                a.y + (a.height - size.height) / 2.0,
            ))
        }
        None => window::Position::Centered,
    }
}

fn resized_centered_origin(origin: iced::Point, old_size: iced::Size, size: iced::Size) -> iced::Point {
    iced::Point::new(
        origin.x + (old_size.width - size.width) / 2.0,
        origin.y + (old_size.height - size.height) / 2.0,
    )
}

fn overlay_settings(size: iced::Size) -> window::Settings {
    let scale = overlay_anchor().map_or(1.0, |a| a.scale);
    #[allow(unused_mut)]
    let mut settings = window::Settings {
        size: overlay_size(size, scale),
        decorations: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        position: overlay_position(size),
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    {
        settings.platform_specific.override_redirect = true;
        settings.platform_specific.application_id = "quickaccent".into();
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_identify_exact_code_points_without_display_helpers() {
        for (variant, expected) in [
            ("ţ", "(U+0163) LATIN SMALL LETTER T WITH CEDILLA"),
            ("Ţ", "(U+0162) LATIN CAPITAL LETTER T WITH CEDILLA"),
            ("\u{0301}", "(U+0301) COMBINING ACUTE ACCENT"),
            ("ꭰ", "(U+AB70) CHEROKEE SMALL LETTER A"),
            ("𐓘", "(U+104D8) OSAGE SMALL LETTER A"),
            ("𑪰", "(U+11AB0) CANADIAN SYLLABICS NATTILIK HI"),
            ("אַ", "(U+05D0) HEBREW LETTER ALEF · (U+05B7) HEBREW POINT PATAH"),
            ("°C", "(U+00B0) DEGREE SIGN · (U+0043) LATIN CAPITAL LETTER C"),
            ("\u{e000}", "(U+E000) UNNAMED CHARACTER"),
            ("", ""),
        ] {
            assert_eq!(character_description(variant), expected);
        }
    }

    #[test]
    fn description_follows_selection_pages_case_and_close() {
        // An existing logical window makes update return tasks without opening a native window.
        let cfg = crate::config::Config::default();
        let mut app = App {
            items_per_page: 1,
            grid: false,
            show_unicode_description: true,
            description_height: 0.0,
            variants: Vec::new(),
            selected_index: 0,
            overlay_window: Some(window::Id::unique()),
            settings_window: None,
            languages: Vec::new(),
            theme_choice: ThemeChoice::Dark,
            theme_light: ThemeChoice::Light,
            theme_dark: ThemeChoice::Dark,
            overlay_scale: 1.0,
            dark: true,
            style_choice: cfg.style_parsed(),
            neon: cfg.neon_parsed(),
            overlay_opened: Instant::now(),
            hold_delay_ms: cfg.hold_delay_ms,
            input_time_ms: cfg.input_time_ms,
            activation_key: cfg.activation_key_parsed(),
            overlay_opacity: cfg.overlay_opacity as f32,
            overlay_radius: cfg.overlay_radius as f32,
            chip_radius: cfg.chip_radius as f32,
        };
        let _ = app.update(Message::ShowOverlay(vec!["ţ".into(), "אַ".into()], 0));
        assert_eq!(app.selected_description(), "(U+0163) LATIN SMALL LETTER T WITH CEDILLA");
        let height = app.description_height;
        let _ = app.update(Message::UpdateSelection(1));
        assert_eq!(app.selected_description(), "(U+05D0) HEBREW LETTER ALEF · (U+05B7) HEBREW POINT PATAH");
        assert_eq!(app.description_height, height);
        let _ = app.update(Message::UpdateSelection(0));
        // Shift replaces the variant list through ShowOverlay, preserving the selected index.
        let _ = app.update(Message::ShowOverlay(vec!["Ţ".into(), "אַ".into()], 0));
        assert_eq!(app.selected_description(), "(U+0162) LATIN CAPITAL LETTER T WITH CEDILLA");
        let id = app.overlay_window.unwrap();
        // Inspect the generated widget tree without opening or rendering a desktop window.
        assert_eq!(app.view(id).as_widget().children().len(), 2);
        app.show_unicode_description = false;
        let _ = app.update(Message::ShowOverlay(vec!["Ţ".into(), "אַ".into()], 0));
        assert_eq!(app.description_height, 0.0);
        assert_eq!(app.view(id).as_widget().children().len(), 1);
        assert_eq!(app.variants, ["Ţ", "אַ"]);
        let _ = app.update(Message::HideOverlay);
        assert!(app.selected_description().is_empty());
    }

    #[test]
    fn grid_is_columns_wide_and_rows_tall() {
        let variants: Vec<String> = ["é", "è", "ê", "ë", "ē", "ė", "ę"].map(String::from).into();
        let (row, _) = overlay_size_for(&variants, 3, false, false);
        let (grid, _) = overlay_size_for(&variants, 3, false, true);
        assert_eq!(grid.height, PICKER_ROW_HEIGHT + 2.0 * GRID_ROW_STEP);
        assert_eq!(grid.width, PADDING + 3.0 * (grid_cell_width(&variants) + CELL_SPACING));
        assert!(grid.width >= row_width_for(&variants[..3]));
        assert_eq!(row.height, PICKER_ROW_HEIGHT);
        // The description sits below every row.
        let (with_desc, desc) = overlay_size_for(&variants, 3, true, true);
        assert_eq!(with_desc.height, grid.height + DESCRIPTION_SPACING + desc);
    }

    #[test]
    fn descriptions_fit_narrow_pages_and_multicodepoint_choices() {
        let variants: Vec<_> = ["ţ", "אַ", "דזש", "𑪰", "\u{0301}", "°C"]
            .into_iter().map(String::from).collect();
        for page_size in [0, 1, 2, 12] {
            let size = overlay_size_for(&variants, page_size, true, false).0;
            assert!(size.width >= window_width_for(&variants, page_size));
            assert!(size.height > PICKER_ROW_HEIGHT);
            for variant in &variants {
                let bounds = description_bounds(&character_description(variant), size.width - 20.0);
                assert!(bounds.width <= size.width - 20.0);
                assert!(bounds.height <= size.height - PICKER_ROW_HEIGHT - DESCRIPTION_SPACING);
            }
            assert_eq!(
                overlay_size_for(&variants, page_size, false, false).0,
                iced::Size::new(window_width_for(&variants, page_size), PICKER_ROW_HEIGHT),
            );
        }
        let single = overlay_size_for(&["ţ".into()], 1, true, false).0;
        let sequence = overlay_size_for(&["t\u{0301}\u{0308}\u{0304}".into()], 1, true, false).0;
        assert!(sequence.height > single.height, "long descriptions must wrap instead of clipping");
        assert!(sequence.width <= DESCRIPTION_MAX_WIDTH);
    }

    #[test]
    fn symbol_glyphs_stay_inside_the_visible_label() {
        use iced::advanced::{
            graphics::text::Paragraph,
            text::{Paragraph as _, Text},
        };
        for variant in [
            "﷼",
            "؋",
            "°C",
            "°F",
            "V\u{0307}",
            "…",
            "\u{0301}",
            "SS",
            "א",
            "אַ",
            "ײַ",
            "דזש",
            "\u{05b7}",
            "Ꭰ",
            "ꭰ",
            "𐓘",
            "𐒰",
            "ᐁ",
            "ᢰ",
            "𑪰",
        ] {
            let content = variant_label(variant);
            let paragraph = Paragraph::with_text(Text {
                content: &content,
                bounds: iced::Size::new(1000.0, 42.0),
                size: 28.0.into(),
                line_height: Default::default(),
                font: iced::Font::DEFAULT,
                horizontal_alignment: iced::alignment::Horizontal::Left,
                vertical_alignment: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: Default::default(),
            });
            let visible_width = paragraph.min_bounds().width;
            let glyphs: Vec<_> = paragraph
                .buffer()
                .layout_runs()
                .flat_map(|run| run.glyphs)
                .collect();
            assert!(!glyphs.is_empty());
            assert!(
                glyphs
                    .iter()
                    .all(|g| g.x >= 0.0 && g.x + g.w <= visible_width + 0.1),
                "{content:?}: glyphs outside visible width {visible_width}"
            );
            let row = vec![variant.to_string(); 4];
            let required_width = 20.0 + 4.0 * (visible_width + 28.0) + 3.0 * 4.0;
            assert!(
                window_width_for(&row, 12) >= required_width,
                "{variant:?}: shaped row is wider than the overlay window"
            );
        }
    }

    #[test]
    fn window_width_grows_with_variant_count() {
        assert!(window_width_for(&["é".into()], 12) < window_width_for(&["é".into(), "é".into()], 12));
        assert!(window_width_for(&["C".into()], 12) < window_width_for(&["°C".into()], 12));
        assert_eq!(window_width_for(&[], 12), PADDING);
    }

    #[test]
    fn zero_shows_the_complete_list_without_counter_space() {
        assert_eq!(page_range(0, 0, 0), 0..0);
        assert_eq!(window_width_for(&[], 0), PADDING);
        let variants = vec!["ᑌ".to_string(); 113];
        for index in 0..variants.len() {
            assert_eq!(page_range(variants.len(), index, 0), 0..variants.len());
        }
        assert_eq!(window_width_for(&variants, 0), row_width_for(&variants));
    }

    #[test]
    fn long_lists_keep_every_selection_on_a_bounded_page() {
        for size in [1, 8, 12, 24, 1000] {
            assert_eq!(page_range(0, 0, size), 0..0);
            for count in [1, 8, 9, 12, 13, 24, 25, 113, 726] {
                for index in 0..count {
                    let page = page_range(count, index, size);
                    assert!(page.contains(&index));
                    assert!(page.len() <= size);
                    assert!(page.end <= count);
                }
            }
            let variants = vec!["ᑌ".to_string(); 113];
            let counter = if variants.len() > size { PAGE_COUNTER_WIDTH } else { 0.0 };
            assert_eq!(window_width_for(&variants, size), row_width_for(&variants[..size.min(variants.len())]) + counter);
        }
        assert_eq!(page_range(25, 11, 12), 0..12);
        assert_eq!(page_range(25, 12, 12), 12..24);
        assert_eq!(page_range(25, 24, 12), 24..25);
        let mut variants = vec!["ᑌ".to_string(); 113];
        assert_eq!(
            window_width_for(&variants, 12),
            row_width_for(&variants[..12]) + PAGE_COUNTER_WIDTH
        );
        // A wider choice on a later page must also fit; the first page is not sufficient.
        variants[90] = "דזש".to_string();
        let width = window_width_for(&variants, 12);
        for page in variants.chunks(12) {
            assert!(width >= row_width_for(page) + PAGE_COUNTER_WIDTH);
        }
        assert!(width < 800.0, "paged picker unexpectedly wide: {width}");
    }

    /// `OVERLAY_ANCHOR` is process-global: tests that set it must not
    /// interleave.
    static ANCHOR_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn centered_resize_preserves_the_center_for_growing_shrinking_and_unchanged_sizes() {
        let origin = iced::Point::new(-1100.0, -535.0);
        let old_size = iced::Size::new(200.0, 70.0);
        for (size, expected) in [
            (iced::Size::new(400.0, 110.0), iced::Point::new(-1200.0, -555.0)),
            (iced::Size::new(100.0, 50.0), iced::Point::new(-1050.0, -525.0)),
            (old_size, origin),
        ] {
            let moved = resized_centered_origin(origin, old_size, size);
            assert_eq!(moved, expected);
            assert_eq!(moved.x + size.width / 2.0, origin.x + old_size.width / 2.0);
            assert_eq!(moved.y + size.height / 2.0, origin.y + old_size.height / 2.0);
        }
    }

    #[test]
    fn overlay_follows_window_in_global_logical_coordinates() {
        let _guard = ANCHOR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        // Screens left of or above the primary screen have negative origins.
        for (anchor, expected) in [
            ((2000.0, 100.0, 1000.0, 800.0), (2400.0, 465.0)),
            ((-1600.0, -900.0, 1200.0, 800.0), (-1100.0, -535.0)),
        ] {
            set_overlay_anchor(Some(anchor));
            let window::Position::Specific(point) = overlay_position(iced::Size::new(200.0, 70.0)) else {
                panic!("expected focused-window position");
            };
            assert_eq!((point.x, point.y), expected);
        }
        let window::Position::Specific(point) = overlay_position(iced::Size::new(200.0, 110.0)) else {
            panic!("expected focused-window position");
        };
        assert_eq!(point.y, -555.0, "centering must include the description height");
        // An unavailable focused window must clear the previous anchor.
        set_overlay_anchor(None);
        assert!(matches!(overlay_position(iced::Size::new(200.0, 70.0)), window::Position::Centered));
    }

    #[test]
    fn scaled_anchor_sizes_and_centers_the_overlay_in_window_units() {
        let _guard = ANCHOR_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        // A 2× XWayland monitor: the window is twice as big in X pixels and
        // still centered on the anchor.
        set_overlay_placement(Some(Anchor { x: 3840.0, y: 0.0, width: 1000.0, height: 800.0, scale: 2.0 }));
        let window::Position::Specific(point) = overlay_position(iced::Size::new(200.0, PICKER_ROW_HEIGHT)) else {
            panic!("expected focused-window position");
        };
        assert_eq!((point.x, point.y), (4140.0, 330.0));
        assert_eq!(
            overlay_settings(iced::Size::new(200.0, PICKER_ROW_HEIGHT)).size,
            iced::Size::new(400.0, PICKER_ROW_HEIGHT * 2.0)
        );
        set_overlay_placement(None);
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    ShowOverlay(Vec<String>, usize),
    UpdateSelection(usize),
    ShowGrid,
    HideOverlay,
    InjectChar,
    WindowOpened(window::Id),
    WindowClosed(window::Id),
    OpenSettings,
    /// Right mouse button pressed in a window of ours (the picker has no
    /// panel icon on Hyprland, so this is its way to Settings).
    RightClicked(window::Id),
    Quit,
    ToggleLanguage(String, bool),
    SetTheme(ThemeChoice),
    /// Palettes used while `SetTheme(System)` (light / dark desktop).
    SetThemeLight(ThemeChoice),
    SetThemeDark(ThemeChoice),
    SetStyle(StyleChoice),
    SetNeon(NeonChoice),
    SetHoldDelay(f32),
    SetInputTime(f32),
    SetActivationKey(ActivationKey),
    SetOverlayOpacity(f32),
    SetOverlayRadius(f32),
    SetChipRadius(f32),
    SetItemsPerPage(f32),
    SetShowUnicodeDescription(bool),
    Noop,
}

pub struct App {
    items_per_page: usize,
    /// The open picker is laid out as a grid (Down arrow).
    grid: bool,
    show_unicode_description: bool,
    description_height: f32,
    variants: Vec<String>,
    selected_index: usize,
    overlay_window: Option<window::Id>,
    /// Scale the open overlay window was sized with (see `Anchor::scale`).
    overlay_scale: f32,
    settings_window: Option<window::Id>,
    /// Enabled languages / symbol sets, in config order.
    languages: Vec<String>,
    /// Appearance from config; `System` follows macOS when a window opens.
    theme_choice: ThemeChoice,
    /// Palettes `System` resolves to on a light / dark desktop.
    theme_light: ThemeChoice,
    theme_dark: ThemeChoice,
    /// Resolved appearance for the open windows (macOS glass adapts to what is
    /// behind it; our text has to follow).
    dark: bool,
    style_choice: StyleChoice,
    neon: NeonChoice,
    /// When the picker opened: the neon animation's clock.
    overlay_opened: Instant,
    hold_delay_ms: u64,
    input_time_ms: u64,
    activation_key: ActivationKey,
    overlay_opacity: f32,
    overlay_radius: f32,
    chip_radius: f32,
}

/// Whether the palette actually drawn is dark. `System` asks the desktop,
/// then the answer is that of the palette it maps to (a dark palette picked
/// for light desktops stays dark).
fn resolve_dark(choice: ThemeChoice, light: ThemeChoice, dark: ThemeChoice) -> bool {
    let effective = crate::theme::effective(choice, light, dark, crate::theme::is_dark(choice));
    crate::theme::is_dark(effective)
}

fn settings_slider<'a>(
    label: &str,
    value: String,
    sl: Element<'a, Message>,
) -> Element<'a, Message> {
    column(vec![
        row(vec![
            text(label.to_string()).size(13).width(Length::Fill).into(),
            text(value).size(13).into(),
        ])
        .into(),
        sl,
    ])
    .spacing(4)
    .into()
}

impl App {
    pub fn new(grab_rx: Arc<Mutex<Option<UnboundedReceiver<GrabEvent>>>>, items_per_page: usize, show_unicode_description: bool) -> (Self, Task<Message>) {
        GRAB_RX.set(grab_rx).ok();
        // Development aid: QUICKACCENT_DEMO=overlay|grid|settings opens that window
        // at startup without needing the keyboard grab (or its permissions).
        let demo = std::env::var("QUICKACCENT_DEMO");
        if let Ok(which) = &demo {
            eprintln!("[QuickAccent] demo mode: {which}");
        }
        let boot = match demo.as_deref() {
            Ok("overlay") => Task::done(Message::ShowOverlay(
                ["é", "è", "ê", "ë", "ē", "ė"].map(String::from).to_vec(),
                1,
            )),
            Ok("grid") => Task::done(Message::ShowOverlay(
                ["é", "è", "ê", "ë", "ē", "ė", "ę", "ě", "ɛ", "ə"].map(String::from).to_vec(),
                4,
            ))
            .chain(Task::done(Message::ShowGrid)),
            Ok("settings") => Task::done(Message::OpenSettings),
            _ => Task::none(),
        };
        let cfg = crate::config::read_config().unwrap_or_default();
        let theme_choice = cfg.theme_parsed();
        let theme_light = cfg.theme_light_parsed();
        let theme_dark = cfg.theme_dark_parsed();
        let activation_key = cfg.activation_key_parsed();
        let style_choice = cfg.style_parsed();
        let neon = cfg.neon_parsed();
        (
            App {
                items_per_page,
                grid: false,
                show_unicode_description,
                description_height: 0.0,
                variants: Vec::new(),
                selected_index: 0,
                overlay_window: None,
                overlay_scale: 1.0,
                settings_window: None,
                languages: cfg.languages,
                theme_choice,
                theme_light,
                theme_dark,
                dark: resolve_dark(theme_choice, theme_light, theme_dark),
                style_choice,
                neon,
                overlay_opened: Instant::now(),
                hold_delay_ms: cfg.hold_delay_ms,
                input_time_ms: cfg.input_time_ms,
                activation_key,
                overlay_opacity: cfg.overlay_opacity as f32,
                overlay_radius: cfg.overlay_radius as f32,
                chip_radius: cfg.chip_radius as f32,
            },
            boot,
        )
    }

    fn resolve_dark(&self) -> bool {
        resolve_dark(self.theme_choice, self.theme_light, self.theme_dark)
    }

    /// The palette drawn right now (see `theme::effective`).
    fn effective_theme(&self) -> ThemeChoice {
        crate::theme::effective(
            self.theme_choice,
            self.theme_light,
            self.theme_dark,
            crate::theme::is_dark(self.theme_choice),
        )
    }

    /// Keep the settings window's native chrome (title bar) on the resolved
    /// theme; iced only paints the content area.
    fn sync_settings_appearance(&self) -> Task<Message> {
        #[cfg(target_os = "macos")]
        if let Some(id) = self.settings_window {
            let dark = self.dark;
            return window::run_with_handle(id, move |handle| {
                use iced::window::raw_window_handle::RawWindowHandle;
                if let RawWindowHandle::AppKit(appkit) = handle.as_raw() {
                    crate::macos::apply_window_appearance(appkit.ns_view.as_ptr(), dark);
                }
            })
            .map(|_| Message::Noop);
        }
        Task::none()
    }

    /// shortcut: the settings window stays solid on macOS, until its title bar
    /// has been checked over a glass backdrop on a Mac.
    fn settings_glass(&self) -> bool {
        self.style_choice == StyleChoice::Glass && !cfg!(target_os = "macos")
    }

    /// Re-read appearance from config (it may have been edited by hand) and
    /// resolve it for the windows about to open.
    fn refresh_from_config(&mut self) {
        let cfg = crate::config::read_config().unwrap_or_default();
        self.theme_choice = cfg.theme_parsed();
        self.theme_light = cfg.theme_light_parsed();
        self.theme_dark = cfg.theme_dark_parsed();
        self.dark = self.resolve_dark();
        self.style_choice = cfg.style_parsed();
        self.neon = cfg.neon_parsed();
        self.hold_delay_ms = cfg.hold_delay_ms;
        self.input_time_ms = cfg.input_time_ms;
        self.activation_key = cfg.activation_key_parsed();
        self.overlay_opacity = cfg.overlay_opacity as f32;
        self.overlay_radius = cfg.overlay_radius as f32;
        self.chip_radius = cfg.chip_radius as f32;
        self.set_items_per_page(cfg.items_per_page);
        self.show_unicode_description = cfg.show_unicode_description;
        self.languages = cfg.languages;
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ShowOverlay(variants, index) => {
                self.selected_index = index;
                if self.overlay_window.is_none() {
                    #[cfg(target_os = "macos")]
                    set_overlay_anchor(crate::macos::focused_window_rect());
                    self.refresh_from_config();
                    self.grid = false;
                    self.overlay_opened = Instant::now();
                }
                let (old_size, _) = self.overlay_layout();
                self.variants = variants;
                let (size, description_height) = self.overlay_layout();
                self.description_height = description_height;

                if let Some(id) = self.overlay_window {
                    return self.resize_overlay(id, old_size, size);
                }

                let settings = overlay_settings(size);
                self.overlay_scale = overlay_anchor().map_or(1.0, |a| a.scale);
                log::debug!(
                    "opening overlay window at {:?}, scale {}",
                    settings.position,
                    self.overlay_scale
                );
                let (id, open_task) = window::open(settings);
                log::debug!("overlay window id {id:?}");
                self.overlay_window = Some(id);
                open_task.map(Message::WindowOpened)
            }
            Message::UpdateSelection(index) => {
                self.selected_index = index;
                Task::none()
            }
            // On InjectChar the injection already happened (Linux: grab
            // thread via uinput; macOS: grab dispatch) — just close.
            Message::ShowGrid => {
                let (old_size, _) = self.overlay_layout();
                self.grid = true;
                let (size, description_height) = self.overlay_layout();
                self.description_height = description_height;
                match self.overlay_window {
                    Some(id) => self.resize_overlay(id, old_size, size),
                    None => Task::none(),
                }
            }
            Message::HideOverlay | Message::InjectChar => {
                self.variants.clear();
                self.grid = false;
                if let Some(id) = self.overlay_window.take() {
                    return window::close(id);
                }
                Task::none()
            }
            Message::WindowOpened(id) => {
                log::debug!("window opened {id:?}");
                #[cfg(target_os = "macos")]
                if self.overlay_window == Some(id) {
                    // Runs on the event-loop thread before the first frame is
                    // shown, so the glass is there from the start.
                    let dark = self.dark;
                    let radius = self.overlay_radius as f64;
                    let glass = self.style_choice == StyleChoice::Glass;
                    return window::run_with_handle(id, move |handle| {
                        use iced::window::raw_window_handle::RawWindowHandle;
                        if let RawWindowHandle::AppKit(appkit) = handle.as_raw() {
                            if glass {
                                crate::macos::attach_glass_backdrop(
                                    appkit.ns_view.as_ptr(),
                                    dark,
                                    radius,
                                );
                            } else {
                                crate::macos::apply_window_appearance(appkit.ns_view.as_ptr(), dark);
                            }
                        }
                    })
                    .map(|_| Message::Noop);
                }
                if self.settings_window == Some(id) {
                    #[cfg(target_os = "macos")]
                    {
                        crate::macos::activate_app();
                        return Task::batch([
                            self.sync_settings_appearance(),
                            window::gain_focus(id),
                        ]);
                    }
                    #[cfg(not(target_os = "macos"))]
                    return window::gain_focus(id);
                }
                Task::none()
            }
            Message::WindowClosed(id) => {
                if self.settings_window == Some(id) {
                    self.settings_window = None;
                }
                if self.overlay_window == Some(id) {
                    self.overlay_window = None;
                    self.variants.clear();
                }
                Task::none()
            }
            Message::RightClicked(id) => {
                if self.overlay_window == Some(id) {
                    return Task::done(Message::OpenSettings);
                }
                Task::none()
            }
            Message::OpenSettings => {
                if let Some(id) = self.settings_window {
                    #[cfg(target_os = "macos")]
                    crate::macos::activate_app();
                    return window::gain_focus(id);
                }
                self.refresh_from_config();
                #[allow(unused_mut)]
                let mut settings = window::Settings {
                    size: iced::Size::new(560.0, 720.0),
                    min_size: Some(iced::Size::new(420.0, 360.0)),
                    position: window::Position::Centered,
                    level: window::Level::Normal,
                    exit_on_close_request: true,
                    // Even in Classic, so switching to Glass shows at once.
                    transparent: !cfg!(target_os = "macos"),
                    ..Default::default()
                };
                #[cfg(target_os = "linux")]
                {
                    // Own class: Hyprland floats it (`hyprland.rs`) and the
                    // overlay's no_focus rule stays off it.
                    settings.platform_specific.application_id =
                        crate::hyprland::SETTINGS_CLASS.into();
                }
                let (id, open_task) = window::open(settings);
                self.settings_window = Some(id);
                open_task.map(Message::WindowOpened)
            }
            Message::Quit => iced::exit(),
            Message::ToggleLanguage(name, enabled) => {
                log::debug!("toggle {name} -> {enabled}");
                if enabled {
                    if !self.languages.contains(&name) {
                        self.languages.push(name);
                    }
                } else {
                    self.languages.retain(|l| *l != name);
                }
                // Apply now; the config watcher will reload once more when the
                // file lands, which is harmless.
                crate::mappings::reload(&self.languages);
                if let Err(e) = crate::config::set_languages(&self.languages) {
                    eprintln!("[QuickAccent] Failed to save languages: {e}");
                }
                Task::none()
            }
            Message::SetTheme(choice) => {
                self.theme_choice = choice;
                self.dark = self.resolve_dark();
                if let Err(e) = crate::config::set_theme(choice) {
                    eprintln!("[QuickAccent] Failed to save theme: {e}");
                }
                self.sync_settings_appearance()
            }
            Message::SetThemeLight(choice) => {
                self.theme_light = choice;
                self.dark = self.resolve_dark();
                if let Err(e) = crate::config::set_theme_light(choice) {
                    eprintln!("[QuickAccent] Failed to save theme_light: {e}");
                }
                self.sync_settings_appearance()
            }
            Message::SetThemeDark(choice) => {
                self.theme_dark = choice;
                self.dark = self.resolve_dark();
                if let Err(e) = crate::config::set_theme_dark(choice) {
                    eprintln!("[QuickAccent] Failed to save theme_dark: {e}");
                }
                self.sync_settings_appearance()
            }
            Message::SetStyle(style) => {
                self.style_choice = style;
                if let Err(e) = crate::config::set_str("style", style.as_str()) {
                    eprintln!("[QuickAccent] Failed to save style: {e}");
                }
                Task::none()
            }
            Message::SetNeon(neon) => {
                self.neon = neon;
                if let Err(e) = crate::config::set_str("neon", neon.as_str()) {
                    eprintln!("[QuickAccent] Failed to save neon: {e}");
                }
                Task::none()
            }
            Message::SetHoldDelay(ms) => {
                self.hold_delay_ms = ms.round().clamp(50.0, 800.0) as u64;
                crate::grab::set_live(
                    self.input_time_ms,
                    self.hold_delay_ms,
                    self.activation_key,
                );
                if let Err(e) = crate::config::set_u64("hold_delay_ms", self.hold_delay_ms) {
                    eprintln!("[QuickAccent] Failed to save hold_delay_ms: {e}");
                }
                Task::none()
            }
            Message::SetInputTime(ms) => {
                self.input_time_ms = ms.round().clamp(50.0, 800.0) as u64;
                crate::grab::set_live(
                    self.input_time_ms,
                    self.hold_delay_ms,
                    self.activation_key,
                );
                if let Err(e) = crate::config::set_u64("input_time_ms", self.input_time_ms) {
                    eprintln!("[QuickAccent] Failed to save input_time_ms: {e}");
                }
                Task::none()
            }
            Message::SetActivationKey(key) => {
                self.activation_key = key;
                crate::grab::set_live(
                    self.input_time_ms,
                    self.hold_delay_ms,
                    self.activation_key,
                );
                if let Err(e) = crate::config::set_activation_key(key) {
                    eprintln!("[QuickAccent] Failed to save activation_key: {e}");
                }
                Task::none()
            }
            Message::SetOverlayOpacity(v) => {
                self.overlay_opacity = v.clamp(0.35, 1.0);
                if let Err(e) =
                    crate::config::set_f64("overlay_opacity", self.overlay_opacity as f64)
                {
                    eprintln!("[QuickAccent] Failed to save overlay_opacity: {e}");
                }
                Task::none()
            }
            Message::SetOverlayRadius(v) => {
                self.overlay_radius = v.clamp(0.0, 28.0);
                if let Err(e) =
                    crate::config::set_f64("overlay_radius", self.overlay_radius as f64)
                {
                    eprintln!("[QuickAccent] Failed to save overlay_radius: {e}");
                }
                Task::none()
            }
            Message::SetChipRadius(v) => {
                self.chip_radius = v.clamp(0.0, 16.0);
                if let Err(e) = crate::config::set_f64("chip_radius", self.chip_radius as f64) {
                    eprintln!("[QuickAccent] Failed to save chip_radius: {e}");
                }
                Task::none()
            }
            Message::SetItemsPerPage(v) => {
                self.set_items_per_page(v.round().clamp(0.0, 30.0) as usize);
                if let Err(e) = crate::config::set_u64("items_per_page", self.items_per_page as u64) {
                    eprintln!("[QuickAccent] Failed to save items_per_page: {e}");
                }
                Task::none()
            }
            Message::SetShowUnicodeDescription(on) => {
                self.show_unicode_description = on;
                if let Err(e) = crate::config::set_bool("show_unicode_description", on) {
                    eprintln!("[QuickAccent] Failed to save show_unicode_description: {e}");
                }
                Task::none()
            }
            Message::Noop => Task::none(),
        }
    }

    /// Also tells the grab thread, which steps through the grid's rows.
    fn set_items_per_page(&mut self, items_per_page: usize) {
        self.items_per_page = items_per_page;
        crate::state_machine::ITEMS_PER_PAGE
            .store(items_per_page, std::sync::atomic::Ordering::Relaxed);
    }

    fn overlay_layout(&self) -> (iced::Size, f32) {
        overlay_size_for(&self.variants, self.items_per_page, self.show_unicode_description, self.grid)
    }

    /// Resize the open overlay from `old_size`, keeping it centered.
    fn resize_overlay(&self, id: window::Id, old_size: iced::Size, size: iced::Size) -> Task<Message> {
        let position = overlay_position(size);
        // Resize and move in window-system units (scaled XWayland monitors).
        let (old_size, size) = (
            overlay_size(old_size, self.overlay_scale),
            overlay_size(size, self.overlay_scale),
        );
        if old_size == size {
            return window::resize(id, size);
        }
        if let window::Position::Specific(point) = position {
            return Task::batch([window::resize(id, size), window::move_to(id, point)]);
        }
        // Centered has no explicit origin: preserve the existing window's center.
        // Read its position before resizing so both operations use the old geometry.
        window::get_position(id).then(move |origin| {
            let move_task = origin.map(|origin| {
                window::move_to(id, resized_centered_origin(origin, old_size, size))
            }).unwrap_or_else(Task::none);
            Task::batch([window::resize(id, size), move_task])
        })
    }

    fn selected_description(&self) -> String {
        self.variants.get(self.selected_index)
            .map(|variant| character_description(variant))
            .unwrap_or_default()
    }

    pub fn view(&self, window_id: window::Id) -> Element<'_, Message> {
        if self.settings_window == Some(window_id) {
            return self.settings_view();
        }
        if self.overlay_window != Some(window_id) || self.variants.is_empty() {
            return container(text(""))
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }

        let colors = crate::theme::overlay_colors(
            self.effective_theme(),
            self.dark,
            self.overlay_opacity,
            self.style_choice,
        );
        let chip = colors.chip;
        let chip_text = colors.chip_text;
        let selected = colors.selected;
        let selected_text = colors.selected_text;
        let panel = colors.panel;
        let rim = colors.rim;
        let chip_radius = self.chip_radius;
        let overlay_radius = self.overlay_radius;

        // Grid cells share one width so the columns line up.
        let grid_cell = self.grid.then(|| grid_cell_width(&self.variants));
        let cell = |i: usize, ch: &String| -> Element<Message> {
            let is_selected = i == self.selected_index;
            let neon = is_selected && self.neon != NeonChoice::Off;
            let label = text(variant_label(ch))
                .size(TEXT_SIZE)
                .font(iced::Font::DEFAULT)
                .shaping(text::Shaping::Advanced)
                .wrapping(text::Wrapping::None);

            let cell = container(label).padding([8.0, CELL_PADDING]).style(
                move |_theme: &Theme| container::Style {
                    // The neon chip draws its own.
                    background: (!neon).then_some(if is_selected { selected } else { chip }.into()),
                    border: if neon { Default::default() } else { rim.rounded(chip_radius) },
                    text_color: Some(if is_selected {
                        selected_text
                    } else {
                        chip_text
                    }),
                    ..Default::default()
                },
            );

            let cell = match grid_cell {
                Some(width) => cell.center_x(width),
                None => cell,
            };
            if neon {
                let time = self.overlay_opened.elapsed().as_secs_f32();
                crate::neon::chip(cell, self.neon, selected, chip_radius, time)
            } else {
                cell.into()
            }
        };

        let picker: Element<Message> = if self.grid {
            let cols = crate::state_machine::grid_columns(self.variants.len(), self.items_per_page);
            column(self.variants.chunks(cols).enumerate().map(|(r, chunk)| {
                row(chunk.iter().enumerate().map(|(c, ch)| cell(r * cols + c, ch)))
                    .spacing(CELL_SPACING)
                    .into()
            }))
            .spacing(CELL_SPACING)
            .into()
        } else {
            self.row_picker(&cell, chip_text)
        };
        let mut content = column![picker]
            .spacing(DESCRIPTION_SPACING)
            .align_x(iced::Alignment::Center);
        if self.show_unicode_description {
            let description = text(self.selected_description())
                .size(DESCRIPTION_SIZE)
                .font(iced::Font::DEFAULT)
                .shaping(text::Shaping::Advanced)
                .wrapping(text::Wrapping::Word)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Center)
                .width(Length::Fill)
                .height(self.description_height)
                .color(chip_text);
            content = content.push(description);
        }

        container(content)
        .padding(10)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_theme: &Theme| container::Style {
            background: Some(panel),
            border: rim.rounded(overlay_radius),
            ..Default::default()
        })
        .into()
    }

    /// The single-row picker: the current page, then the position counter.
    fn row_picker<'a>(
        &'a self,
        cell: &impl Fn(usize, &'a String) -> Element<'a, Message>,
        chip_text: Color,
    ) -> Element<'a, Message> {
        let page = page_range(self.variants.len(), self.selected_index, self.items_per_page);
        let mut cells: Vec<Element<Message>> = self
            .variants
            .iter()
            .enumerate()
            .skip(page.start)
            .take(page.len())
            .map(|(i, ch)| cell(i, ch))
            .collect();
        if self.items_per_page > 0 && self.variants.len() > self.items_per_page {
            cells.push(
                container(
                    text(format!(
                        "{}/{}",
                        self.selected_index + 1,
                        self.variants.len()
                    ))
                    .size(14)
                    .color(chip_text),
                )
                .center_x(PAGE_COUNTER_WIDTH)
                .into(),
            );
        }
        row(cells).spacing(CELL_SPACING).align_y(iced::Alignment::Center).into()
    }

    fn settings_pick_list<'a, T: ToString + PartialEq + Clone + 'a, const N: usize>(
        &self,
        options: [T; N],
        selected: T,
        on_selected: fn(T) -> Message,
    ) -> Element<'a, Message> {
        let list = pick_list(options, Some(selected), on_selected).width(Length::Fill);
        if !self.settings_glass() {
            return list.into();
        }
        list.style(|theme, status| {
            let style = pick_list::default(theme, status);
            pick_list::Style { border: style.border.rounded(16), ..style }
        })
        // Over other controls, with no blur of its own: solid.
        .menu_style(|theme| iced::overlay::menu::Style {
            background: theme.palette().background.into(),
            ..iced::overlay::menu::default(theme)
        })
        .into()
    }

    fn settings_view(&self) -> Element<'_, Message> {
        let section = |title: &str, names: &'static [&'static str]| -> Element<'_, Message> {
            let rows = names.chunks(SETTINGS_COLUMNS).map(|chunk| {
                let mut cells: Vec<Element<Message>> = chunk
                    .iter()
                    .map(|name| {
                        let enabled = self.languages.iter().any(|l| l == name);
                        checkbox(*name, enabled)
                            .on_toggle(move |on| Message::ToggleLanguage(name.to_string(), on))
                            .width(Length::Fill)
                            .into()
                    })
                    .collect();
                // Keep the grid aligned on a short last row.
                while cells.len() < SETTINGS_COLUMNS {
                    cells.push(iced::widget::Space::with_width(Length::Fill).into());
                }
                row(cells).spacing(8).into()
            });
            column(
                std::iter::once(text(title.to_string()).size(15).into())
                    .chain(rows)
                    .collect::<Vec<Element<Message>>>(),
            )
            .spacing(8)
            .into()
        };

        // Following the system: choose what "light" and "dark" mean.
        let system_palettes: Vec<Element<'_, Message>> = if self.theme_choice == ThemeChoice::System {
            vec![row_of![
                column_of![
                    text("Light desktop").size(13),
                    self.settings_pick_list(
                        ThemeChoice::PALETTES,
                        self.theme_light,
                        Message::SetThemeLight,
                    ),
                ]
                .spacing(4)
                .width(Length::Fill),
                column_of![
                    text("Dark desktop").size(13),
                    self.settings_pick_list(
                        ThemeChoice::PALETTES,
                        self.theme_dark,
                        Message::SetThemeDark,
                    ),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(12)
            .into()]
        } else {
            Vec::new()
        };
        let appearance: Element<'_, Message> = column(vec![
            text("Appearance").size(15).into(),
            self.settings_pick_list(ThemeChoice::ALL, self.theme_choice, Message::SetTheme),
        ]
        .into_iter()
        .chain(system_palettes)
        .chain(vec![
            row_of![
                column_of![
                    text("Style").size(13),
                    self.settings_pick_list(StyleChoice::ALL, self.style_choice, Message::SetStyle),
                ]
                .spacing(4)
                .width(Length::Fill),
                column_of![
                    text("Neon selection").size(13),
                    self.settings_pick_list(NeonChoice::ALL, self.neon, Message::SetNeon),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(12)
            .into(),
            settings_slider(
                "Overlay opacity",
                format!("{:.0}%", self.overlay_opacity * 100.0),
                slider(
                    35.0..=100.0,
                    self.overlay_opacity * 100.0,
                    |v| Message::SetOverlayOpacity(v / 100.0),
                )
                .into(),
            ),
            settings_slider(
                "Corner radius",
                format!("{:.0} px", self.overlay_radius),
                slider(0.0..=28.0, self.overlay_radius, Message::SetOverlayRadius).into(),
            ),
            settings_slider(
                "Chip radius",
                format!("{:.0} px", self.chip_radius),
                slider(0.0..=16.0, self.chip_radius, Message::SetChipRadius).into(),
            ),
        ])
        .collect::<Vec<Element<'_, Message>>>())
        .spacing(10)
        .into();

        let behaviour: Element<'_, Message> = column(vec![
            text("Behaviour").size(15).into(),
            settings_slider(
                "Hold delay",
                format!("{} ms", self.hold_delay_ms),
                slider(50.0..=800.0, self.hold_delay_ms as f32, Message::SetHoldDelay).into(),
            ),
            text("How long to hold a letter before Space shows the picker.")
                .size(11)
                .into(),
            settings_slider(
                "Input time",
                format!("{} ms", self.input_time_ms),
                slider(50.0..=800.0, self.input_time_ms as f32, Message::SetInputTime).into(),
            ),
            text("Minimum hold before a picked accent is committed.")
                .size(11)
                .into(),
            text("Activation key").size(13).into(),
            self.settings_pick_list(
                ActivationKey::ALL,
                self.activation_key,
                Message::SetActivationKey,
            ),
            settings_slider(
                "Items per page",
                if self.items_per_page == 0 {
                    "All".to_string()
                } else {
                    self.items_per_page.to_string()
                },
                slider(0.0..=30.0, self.items_per_page as f32, Message::SetItemsPerPage).into(),
            ),
            text("Split long pickers into pages; All shows every choice in one row.")
                .size(11)
                .into(),
            checkbox("Show Unicode name below the picker", self.show_unicode_description)
                .on_toggle(Message::SetShowUnicodeDescription)
                .into(),
        ])
        .spacing(8)
        .into();

        let body = column(vec![
            text("QuickAccent").size(22).into(),
            text("Hold a letter, press Space, pick a variant, release the letter.")
                .size(13)
                .into(),
            appearance,
            behaviour,
            section("Languages", crate::mappings::LANGUAGES),
            section("Symbol sets", crate::mappings::SYMBOL_SETS),
            text(format!(
                "Changes apply immediately and are saved to {}",
                crate::config::config_path().display()
            ))
            .size(11)
            .into(),
        ])
        .spacing(18)
        .padding(24);

        let glass = self.settings_glass();
        let opacity = self.overlay_opacity;
        container(scrollable(body))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |theme: &Theme| {
                let base = theme.palette().background;
                container::Style {
                    background: Some(if glass {
                        crate::theme::glass_panel(base, opacity)
                    } else {
                        base.into()
                    }),
                    ..Default::default()
                }
            })
            .into()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let neon_frames = if self.overlay_window.is_some() && self.neon != NeonChoice::Off {
            iced::time::every(Duration::from_millis(40)).map(|_| Message::Noop)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            neon_frames,
            Subscription::run(grab_subscription),
            Subscription::run(ui_subscription),
            window::close_events().map(Message::WindowClosed),
            iced::event::listen_with(|event, _status, window| match event {
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                    iced::mouse::Button::Right,
                )) => Some(Message::RightClicked(window)),
                _ => None,
            }),
        ])
    }

    /// Per-window UI scale: the overlay is sized in window-system units
    /// (`Anchor::scale` of them per logical pixel); other windows are 1:1.
    pub fn scale_factor(&self, window_id: window::Id) -> f64 {
        if self.overlay_window == Some(window_id) {
            f64::from(self.overlay_scale)
        } else {
            1.0
        }
    }

    pub fn theme(&self, _window_id: window::Id) -> Theme {
        let theme = crate::theme::iced_theme(self.effective_theme(), self.dark);
        // Only the settings window draws with it; the picker has its own colors.
        if self.settings_glass() {
            crate::theme::glass_theme(&theme)
        } else {
            theme
        }
    }

    /// Window backgrounds. See-through, so rounded corners and glass show;
    /// each view paints its own background.
    pub fn style(&self, theme: &Theme) -> iced::daemon::Appearance {
        iced::daemon::Appearance {
            background_color: Color::TRANSPARENT,
            text_color: theme.palette().text,
        }
    }
}

fn ui_subscription() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(8, |mut output| async move {
        let mut rx = ui_channel()
            .rx
            .lock()
            .unwrap()
            .take()
            .expect("ui channel already taken");
        while let Some(event) = rx.recv().await {
            let msg = match event {
                UiEvent::OpenSettings => Message::OpenSettings,
                UiEvent::Quit => Message::Quit,
            };
            output.send(msg).await.ok();
        }
        std::future::pending::<()>().await;
    })
}

fn grab_subscription() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(50, |mut output| async move {
        let rx_holder = GRAB_RX.get().expect("GRAB_RX not initialized");
        let mut rx = rx_holder
            .lock()
            .unwrap()
            .take()
            .expect("grab_rx already taken");

        // recv() returns None when the grab side is gone (grab disabled or
        // its thread died) — stop instead of busy-looping on a closed channel.
        while let Some(event) = rx.recv().await {
            let msg = match event {
                GrabEvent::ShowOverlay { variants, index } => Message::ShowOverlay(variants, index),
                GrabEvent::UpdateSelection(index) => Message::UpdateSelection(index),
                GrabEvent::ShowGrid => Message::ShowGrid,
                GrabEvent::HideOverlay => Message::HideOverlay,
                GrabEvent::InjectChar(_) => Message::InjectChar,
                GrabEvent::FalseStart => Message::HideOverlay,
            };
            output.send(msg).await.ok();
        }
        std::future::pending::<()>().await;
    })
}
