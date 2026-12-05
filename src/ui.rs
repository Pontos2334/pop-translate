use crate::{
    api::Event,
    cli::Tab,
    config::Config,
    desktop::{self, Screenshot},
    history::{History, HistoryEntry},
    screenshot_preview,
    service::{Request, RequestTask, Service},
    state::{Entry, PageState},
};
use gpui_kit::assets::IconName;
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::base::motion::{Easing, MotionReveal, Presence, Spring, Transition, spring};
use gpui_kit::component::{
    Icon, Sizable, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    kbd::Kbd,
    scroll::ScrollableElement,
    text::{TextView, TextViewState, TextViewStyle},
    tooltip::Tooltip,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

fn index(t: Tab) -> usize {
    match t {
        Tab::Auto | Tab::Translate => 0,
        Tab::Explain => 1,
        Tab::Chat => 2,
        Tab::Vision => 3,
    }
}

const TABS: [Tab; 4] = [Tab::Translate, Tab::Explain, Tab::Chat, Tab::Vision];

// Match the quieter reading scale in screenshot_v3.png: small context,
// regular-weight output and generous space between baselines.
const SOURCE_FONT_SIZE: f32 = 12.;
const SOURCE_LINE_HEIGHT: f32 = 24.;
const TRANSLATION_FONT_SIZE: f32 = 16.;
const TRANSLATION_LINE_HEIGHT: f32 = 34.;
const BODY_FONT_SIZE: f32 = 15.;
const BODY_LINE_HEIGHT: f32 = 28.;

// ── Fresh High-Contrast Light Themes (No Dark Green / No Dark Blue) ─────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThemePreset {
    Lavender,
    Aqua,
    Sky,
    Peach,
    Apricot,
}

const THEME_PRESETS: [ThemePreset; 5] = [
    ThemePreset::Lavender,
    ThemePreset::Aqua,
    ThemePreset::Sky,
    ThemePreset::Peach,
    ThemePreset::Apricot,
];

#[derive(Clone, Copy)]
struct Palette {
    surface: u32,
    source_bg: u32,
    chrome: u32,
    canvas: u32,
    canvas_hover: u32,
    ink: u32,
    ink_soft: u32,
    muted: u32,
    faint: u32,
    line: u32,
    line_soft: u32,
    accent: u32,
    accent_hover: u32,
    accent_active: u32,
    accent_soft: u32,
    accent_soft_hover: u32,
    accent_line: u32,
    accent_ring: u32,
    swatch: u32,
    hue: f32,
}

impl ThemePreset {
    fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "aqua" | "mint" => Self::Aqua,
            "sky" => Self::Sky,
            "peach" | "sakura" => Self::Peach,
            "apricot" | "warm" => Self::Apricot,
            _ => Self::Lavender,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Lavender => "lavender",
            Self::Aqua => "aqua",
            Self::Sky => "sky",
            Self::Peach => "peach",
            Self::Apricot => "apricot",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Lavender => "丁香紫",
            Self::Aqua => "海盐青",
            Self::Sky => "晴空蓝",
            Self::Peach => "蜜桃粉",
            Self::Apricot => "晨曦杏",
        }
    }

    const fn palette(self) -> Palette {
        match self {
            Self::Lavender => Palette {
                surface: 0xffffff,
                source_bg: 0xf6f2fb,
                chrome: 0xf1ecf7,
                canvas: 0xe5ddf0,
                canvas_hover: 0xd8cce8,
                ink: 0x2b2435,
                ink_soft: 0x4c4459,
                muted: 0x6f687d,
                faint: 0x625775,
                line: 0xc9bddb,
                line_soft: 0xdad1e8,
                accent: 0x59328a,
                accent_hover: 0x482673,
                accent_active: 0x391c5d,
                accent_soft: 0xe9ddf8,
                accent_soft_hover: 0xdccaf3,
                accent_line: 0xb99ede,
                accent_ring: 0x764baf,
                swatch: 0x7c4cc9,
                hue: 0.75,
            },
            Self::Aqua => Palette {
                surface: 0xffffff,
                source_bg: 0xf0fbfc,
                chrome: 0xe7f7f9,
                canvas: 0xd5eff3,
                canvas_hover: 0xc1e5ec,
                ink: 0x102326,
                ink_soft: 0x213d42,
                muted: 0x395c61,
                faint: 0x4c6f75,
                line: 0xa9d7de,
                line_soft: 0xc6e7ec,
                accent: 0x0b7f8a,
                accent_hover: 0x086a73,
                accent_active: 0x06565e,
                accent_soft: 0xdcf6f8,
                accent_soft_hover: 0xc6edf0,
                accent_line: 0x7ecbd4,
                accent_ring: 0x199eaa,
                swatch: 0x14a4b2,
                hue: 0.51,
            },
            Self::Sky => Palette {
                surface: 0xffffff,
                source_bg: 0xf2f8ff,
                chrome: 0xeaf3fe,
                canvas: 0xd8e9fc,
                canvas_hover: 0xc3ddf9,
                ink: 0x112033,
                ink_soft: 0x233852,
                muted: 0x3d5573,
                faint: 0x516987,
                line: 0xb1cef0,
                line_soft: 0xcce0f7,
                accent: 0x166ec7,
                accent_hover: 0x115ba6,
                accent_active: 0x0d4a88,
                accent_soft: 0xe2f0ff,
                accent_soft_hover: 0xcee5fe,
                accent_line: 0x8bc0f4,
                accent_ring: 0x2e8be6,
                swatch: 0x2b8ae8,
                hue: 0.58,
            },
            Self::Peach => Palette {
                surface: 0xffffff,
                source_bg: 0xfff5f7,
                chrome: 0xfeedf0,
                canvas: 0xfcdbe2,
                canvas_hover: 0xf8c8d2,
                ink: 0x261519,
                ink_soft: 0x42262c,
                muted: 0x634148,
                faint: 0x78555c,
                line: 0xebb9c3,
                line_soft: 0xf4d2d9,
                accent: 0xc23c56,
                accent_hover: 0xa62f46,
                accent_active: 0x8b2438,
                accent_soft: 0xfee4e9,
                accent_soft_hover: 0xfbd2da,
                accent_line: 0xee9ead,
                accent_ring: 0xde5671,
                swatch: 0xe55b77,
                hue: 0.97,
            },
            Self::Apricot => Palette {
                surface: 0xffffff,
                source_bg: 0xfffaf2,
                chrome: 0xfdf4e6,
                canvas: 0xf8e7cd,
                canvas_hover: 0xf2d9b3,
                ink: 0x241b0f,
                ink_soft: 0x3f311d,
                muted: 0x5f4b32,
                faint: 0x735e43,
                line: 0xe4c79a,
                line_soft: 0xefdcbd,
                accent: 0xb45509,
                accent_hover: 0x974506,
                accent_active: 0x7d3804,
                accent_soft: 0xfeecd6,
                accent_soft_hover: 0xfcddb8,
                accent_line: 0xebb475,
                accent_ring: 0xd4711c,
                swatch: 0xe37c22,
                hue: 0.08,
            },
        }
    }
}

const SUCCESS: u32 = 0x1a684c;
const SUCCESS_SOFT: u32 = 0xdff2ea;
const SUCCESS_LINE: u32 = 0x93d1b7;

const DANGER: u32 = 0xaf2243;
const DANGER_HOVER: u32 = 0x911936;
const DANGER_SOFT: u32 = 0xfce4ea;
const DANGER_LINE: u32 = 0xe6a1b3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Success,
    Error,
}

fn tab_icon(tab: Tab) -> IconName {
    match tab {
        Tab::Auto | Tab::Translate => IconName::Languages,
        Tab::Explain => IconName::BookOpenText,
        Tab::Chat => IconName::MessageCircle,
        Tab::Vision => IconName::Image,
    }
}

fn tab_shortcut(tab: Tab) -> &'static str {
    match tab {
        Tab::Auto | Tab::Translate => "S",
        Tab::Explain => "W",
        Tab::Chat => "C",
        Tab::Vision => "V",
    }
}

fn tint_shadow(hue: f32, y: f32, blur: f32, spread: f32, alpha: f32) -> BoxShadow {
    BoxShadow::new(px(0.), px(y), hsla(hue, 0.34, 0.16, alpha))
        .blur_radius(px(blur))
        .spread_radius(px(spread))
}

fn card_shadow(p: Palette, focused: bool) -> Vec<BoxShadow> {
    if focused {
        vec![
            BoxShadow::new(px(0.), px(2.), hsla(p.hue, 0.36, 0.42, 0.10))
                .blur_radius(px(5.))
                .spread_radius(px(0.)),
        ]
    } else {
        Vec::new()
    }
}

fn toast_shadow(p: Palette, strength: f32) -> Vec<BoxShadow> {
    let s = strength.clamp(0., 1.);
    vec![
        tint_shadow(p.hue, 6., 10., -3., 0.14 * s),
        tint_shadow(p.hue, 2., 3., -1., 0.07 * s),
    ]
}

fn spring_pill() -> Spring {
    Spring::new(Duration::from_millis(210))
        .with_damping(0.88)
        .with_epsilon(0.25)
}

fn spring_reveal() -> Spring {
    Spring::new(Duration::from_millis(200))
        .with_damping(0.96)
        .with_epsilon(0.008)
}

fn markdown_style(p: Palette) -> TextViewStyle {
    let mut code_block = StyleRefinement::default();
    code_block.background = Some(rgb(p.source_bg).into());
    code_block.border_color = Some(rgb(p.line).into());
    code_block.corner_radii = CornersRefinement {
        top_left: Some(px(9.).into()),
        top_right: Some(px(9.).into()),
        bottom_left: Some(px(9.).into()),
        bottom_right: Some(px(9.).into()),
    };
    TextViewStyle::default()
        .paragraph_gap(rems(0.65))
        .inline_code(HighlightStyle {
            color: Some(rgb(p.accent).into()),
            background_color: Some(rgb(p.accent_soft).into()),
            font_weight: Some(FontWeight::MEDIUM),
            ..HighlightStyle::default()
        })
        .code_block(code_block)
}

fn apply_theme(
    cx: &mut App,
    preset: ThemePreset,
    system_font: Option<&str>,
    mono_font: Option<&str>,
    initial: bool,
) {
    if initial {
        Theme::change(ThemeMode::Light, None, cx);
    }
    let p = preset.palette();
    Theme::update(cx, |theme| {
        if initial {
            theme.font_size = px(14.);
            theme.mono_font_size = px(13.);
            if let Some(font) = system_font {
                theme.font_family = font.to_owned().into();
            }
            if let Some(font) = mono_font {
                theme.mono_font_family = font.to_owned().into();
            }
            theme.radius = px(8.);
            theme.radius_lg = px(12.);
            theme.shadow = false;
            theme.focus_ring = false;
        }

        let c = &mut theme.colors;
        c.background = rgb(p.surface).into();
        c.foreground = rgb(p.ink).into();
        c.border = rgb(p.line).into();
        c.input = rgb(p.line).into();
        c.ring = rgb(p.accent_ring).into();
        c.caret = rgb(p.accent).into();
        c.selection = rgb(p.accent_soft).into();

        c.primary = rgb(p.accent).into();
        c.primary_hover = rgb(p.accent_hover).into();
        c.primary_active = rgb(p.accent_active).into();
        c.primary_foreground = rgb(0xffffff).into();

        c.button = rgb(p.surface).into();
        c.button_hover = rgb(p.canvas).into();
        c.button_active = rgb(p.canvas_hover).into();
        c.button_foreground = rgb(p.ink_soft).into();

        c.button_primary = rgb(p.accent).into();
        c.button_primary_hover = rgb(p.accent_hover).into();
        c.button_primary_active = rgb(p.accent_active).into();
        c.button_primary_foreground = rgb(0xffffff).into();

        c.button_secondary = rgb(p.canvas).into();
        c.button_secondary_hover = rgb(p.canvas_hover).into();
        c.button_secondary_active = rgb(p.line).into();
        c.button_secondary_foreground = rgb(p.ink_soft).into();

        c.button_danger = rgb(DANGER_SOFT).into();
        c.button_danger_hover = rgb(0xf8dfe5).into();
        c.button_danger_active = rgb(DANGER_LINE).into();
        c.button_danger_foreground = rgb(DANGER).into();

        c.button_success = rgb(SUCCESS_SOFT).into();
        c.button_success_hover = rgb(0xdcf1e7).into();
        c.button_success_active = rgb(SUCCESS_LINE).into();
        c.button_success_foreground = rgb(SUCCESS).into();

        c.secondary = rgb(p.canvas).into();
        c.secondary_hover = rgb(p.canvas_hover).into();
        c.secondary_active = rgb(p.line).into();
        c.secondary_foreground = rgb(p.ink_soft).into();

        c.accent = rgb(p.accent_soft).into();
        c.accent_foreground = rgb(p.accent).into();

        c.muted = rgb(p.canvas).into();
        c.muted_foreground = rgb(p.muted).into();

        c.danger = rgb(DANGER).into();
        c.danger_hover = rgb(DANGER_HOVER).into();
        c.danger_active = rgb(0x8f243d).into();
        c.danger_foreground = rgb(0xffffff).into();

        c.success = rgb(SUCCESS).into();
        c.success_hover = rgb(0x23664e).into();
        c.success_active = rgb(0x1c533f).into();
        c.success_foreground = rgb(0xffffff).into();

        c.popover = rgb(p.surface).into();
        c.popover_foreground = rgb(p.ink).into();

        c.link = rgb(p.accent).into();
        c.link_hover = rgb(p.accent_hover).into();
        c.link_active = rgb(p.accent_active).into();

        c.scrollbar = hsla(p.hue, 0.20, 0.50, 0.0);
        c.scrollbar_thumb = hsla(p.hue, 0.22, 0.52, 0.34);
        c.scrollbar_thumb_hover = hsla(p.hue, 0.28, 0.45, 0.56);

        c.tab = rgb(p.chrome).into();
        c.tab_active = rgb(p.surface).into();
        c.tab_active_foreground = rgb(p.accent).into();
        c.tab_bar = rgb(p.chrome).into();
        c.tab_bar_segmented = rgb(p.canvas).into();
        c.tab_foreground = rgb(p.muted).into();
    });
}

// ── Reusable Quiet UI Primitives ────────────────────────────────────────────

fn keycap(p: Palette, label: &'static str) -> impl IntoElement {
    div()
        .px(px(6.))
        .py(px(2.))
        .min_w(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(rgb(p.surface))
        .border_1()
        .border_b_2()
        .border_color(rgb(p.line))
        .text_size(px(12.5))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(p.ink))
        .line_height(px(16.))
        .child(label)
}

fn shortcut_item(p: Palette, key: &'static str, desc: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(keycap(p, key))
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(p.ink_soft))
                .whitespace_nowrap()
                .child(desc),
        )
}

fn pulse_opacity(phase: u8) -> f32 {
    const STEPS: [f32; 6] = [0.42, 0.65, 0.90, 1.0, 0.85, 0.60];
    STEPS[(phase as usize) % STEPS.len()]
}

fn live_dot(color: u32, opacity: f32) -> impl IntoElement {
    div()
        .w(px(7.))
        .h(px(7.))
        .rounded_full()
        .bg(rgb(color))
        .opacity(opacity)
        .flex_shrink_0()
}

fn skeleton_lines(p: Palette, pulse_phase: u8) -> impl IntoElement {
    let widths = [0.92f32, 0.78, 0.54];
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .pt_1()
        .children(widths.into_iter().enumerate().map(move |(idx, ratio)| {
            div()
                .h(px(14.))
                .w(relative(ratio))
                .rounded(px(6.))
                .bg(rgb(p.canvas))
                .opacity(0.45 + 0.45 * pulse_opacity(pulse_phase.wrapping_add(idx as u8)))
        }))
}

fn tooltip_with_key(
    label: &'static str,
    shortcut: Option<&'static str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let mut tip = Tooltip::new(label);
        if let Some(key) = shortcut
            && let Ok(stroke) = Keystroke::parse(key)
        {
            tip = tip.key_binding(Some(Kbd::new(stroke)));
        }
        tip.build(window, cx)
    }
}

fn quiet_action_pill(
    p: Palette,
    id: impl Into<ElementId>,
    icon: IconName,
    label: Option<&'static str>,
    active: bool,
    success: bool,
    disabled: bool,
) -> Stateful<Div> {
    let fg = if disabled {
        p.faint
    } else if success {
        SUCCESS
    } else if active {
        p.accent
    } else {
        p.ink_soft
    };
    let bg_color = if success {
        Some(SUCCESS_SOFT)
    } else if active {
        Some(p.accent_soft)
    } else {
        None
    };
    let border_col = if success {
        Some(SUCCESS_LINE)
    } else if active {
        Some(p.accent_line)
    } else {
        None
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .h(px(30.))
        .when(label.is_some(), |d| d.px(px(10.)))
        .when(label.is_none(), |d| d.w(px(30.)))
        .rounded(px(8.))
        .border_1()
        .border_color(match border_col {
            Some(c) => hsla(0., 0., 0., 0.).blend(rgb(c).into()),
            None => transparent_black(),
        })
        .when_some(bg_color, |d, c| d.bg(rgb(c)))
        .text_color(rgb(fg))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .when(!disabled, |d| {
            d.cursor_pointer().hover(move |s| {
                if success {
                    s.bg(rgb(SUCCESS_SOFT)).text_color(rgb(SUCCESS))
                } else if active {
                    s.bg(rgb(p.accent_soft_hover)).text_color(rgb(p.accent))
                } else {
                    s.bg(rgb(p.canvas)).text_color(rgb(p.ink))
                }
            })
        })
        .child(Icon::new(icon).size(px(15.)).text_color(rgb(fg)))
        .when_some(label, |d, text| d.child(text))
}

fn header_icon_btn(
    p: Palette,
    id: impl Into<ElementId>,
    icon: IconName,
    active: bool,
    danger_hover: bool,
) -> Stateful<Div> {
    let fg = if active { p.accent } else { p.ink_soft };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(30.))
        .h(px(30.))
        .rounded(px(8.))
        .border_1()
        .border_color(if active {
            rgb(p.accent_line).into()
        } else {
            transparent_black()
        })
        .when(active, |d| d.bg(rgb(p.accent_soft)))
        .text_color(rgb(fg))
        .cursor_pointer()
        .hover(move |s| {
            if danger_hover {
                s.bg(rgb(DANGER_SOFT)).text_color(rgb(DANGER))
            } else if active {
                s.bg(rgb(p.accent_soft_hover)).text_color(rgb(p.accent))
            } else {
                s.bg(rgb(p.canvas)).text_color(rgb(p.ink))
            }
        })
        .child(Icon::new(icon).size(px(16.5)).text_color(rgb(fg)))
}

fn primary_pill_btn(
    p: Palette,
    id: impl Into<ElementId>,
    icon: IconName,
    label: &'static str,
    danger: bool,
) -> Stateful<Div> {
    if danger {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .gap(px(5.5))
            .h(px(32.))
            .px(px(12.))
            .rounded(px(8.))
            .bg(rgb(DANGER_SOFT))
            .border_1()
            .border_color(rgb(DANGER_LINE))
            .text_color(rgb(DANGER))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0xf8d4de)).border_color(rgb(0xdc859d)))
            .child(Icon::new(icon).size(px(13.5)).text_color(rgb(DANGER)))
            .child(label)
    } else {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(32.))
            .px(px(13.))
            .rounded(px(8.))
            .bg(rgb(p.accent))
            .text_color(rgb(0xffffff))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(p.accent_hover)))
            .active(move |s| s.bg(rgb(p.accent_active)))
            .child(Icon::new(icon).size(px(15.)).text_color(rgb(0xffffff)))
            .child(label)
    }
}

fn theme_chip(
    id: impl Into<ElementId>,
    preset: ThemePreset,
    selected: bool,
    current_p: Palette,
) -> Stateful<Div> {
    let tp = preset.palette();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.))
        .h(px(32.))
        .px(px(11.))
        .rounded(px(8.))
        .bg(rgb(if selected {
            tp.accent_soft
        } else {
            current_p.surface
        }))
        .border_1()
        .border_color(rgb(if selected {
            tp.accent_ring
        } else {
            current_p.line
        }))
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if selected {
            tp.accent
        } else {
            current_p.ink_soft
        }))
        .cursor_pointer()
        .hover(move |s| {
            s.bg(rgb(tp.accent_soft))
                .border_color(rgb(tp.accent_line))
                .text_color(rgb(tp.accent))
        })
        .child(
            div()
                .w(px(12.))
                .h(px(12.))
                .rounded_full()
                .bg(rgb(tp.swatch))
                .border_1()
                .border_color(rgb(tp.accent))
                .flex_shrink_0(),
        )
        .child(preset.label())
        .when(selected, |d| {
            d.child(
                Icon::new(IconName::Check)
                    .size(px(13.5))
                    .text_color(rgb(tp.accent)),
            )
        })
}

// ── Page & Application State ────────────────────────────────────────────────

struct RenderEntry {
    body: Entity<TextViewState>,
    reason: Entity<TextViewState>,
}

struct Page {
    state: PageState,
    body: Entity<TextViewState>,
    reason: Entity<TextViewState>,
    rows: Vec<RenderEntry>,
    scroll: ScrollHandle,
    pending_reply_scroll: Option<usize>,
    job: Option<RequestTask>,
    receive: Option<Task<()>>,
    reason_expanded: bool,
}

impl Page {
    fn new(model: String, cx: &mut App) -> Self {
        Self {
            state: PageState::new(model),
            body: cx.new(|cx| TextViewState::markdown("", cx)),
            reason: cx.new(|cx| TextViewState::markdown("", cx)),
            rows: vec![],
            scroll: ScrollHandle::new(),
            pending_reply_scroll: None,
            job: None,
            receive: None,
            reason_expanded: false,
        }
    }
    fn cancel(&mut self) {
        self.pending_reply_scroll = None;
        if let Some(job) = self.job.take() {
            job.abort();
        }
        self.receive = None;
        self.state.cancel();
        self.rows.truncate(self.state.entries.len());
    }
    fn clear(&mut self, cx: &mut App) {
        self.cancel();
        self.state.clear();
        self.rows.clear();
        self.scroll.set_offset(Point::default());
        self.body.update(cx, |s, cx| s.set_text("", cx));
        self.reason.update(cx, |s, cx| s.set_text("", cx));
    }
    fn sync_rows(&mut self, cx: &mut App) {
        self.rows.truncate(self.state.entries.len());
        for e in self.state.entries.iter().skip(self.rows.len()) {
            self.rows.push(RenderEntry {
                body: cx.new(|cx| TextViewState::markdown(&e.content, cx)),
                reason: cx.new(|cx| TextViewState::markdown(&e.reasoning, cx)),
            });
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
        }
    }
}

#[derive(Clone, Copy)]
enum RequestAction {
    None,
    Send,
    Replay(usize),
}

struct PendingUpload {
    request: Request,
    action: RequestAction,
    characters: usize,
}

struct HistoryPanel {
    previous_focus: Option<FocusHandle>,
    entries: Option<anyhow::Result<Vec<HistoryEntry>>>,
    selected: Option<usize>,
    list_scroll: UniformListScrollHandle,
    detail_scroll: ScrollHandle,
    _load: Task<()>,
}

pub struct PopTranslate {
    config: Config,
    directory: PathBuf,
    service: Service,
    runtime: tokio::runtime::Handle,
    source: String,
    tab: Tab,
    tab_epoch: u64,
    view_epoch: u64,
    tab_rects: Option<[(Pixels, Pixels); 4]>,
    mode_rects: [Option<[(Pixels, Pixels); 2]>; 2],
    pages: [Page; 4],
    thinking: bool,
    detailed: bool,
    vision_detailed: bool,
    source_expanded: bool,
    source_overflow: bool,
    source_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    editing_source: bool,
    editing_message: Option<(Tab, usize)>,
    show_settings: bool,
    history_panel: Option<HistoryPanel>,
    show_help: bool,
    show_theme_picker: bool,
    theme: ThemePreset,
    pulse_phase: u8,
    pinned: bool,
    composer: Entity<TextareaState>,
    composer_drafts: [String; 2],
    source_editor: Entity<TextareaState>,
    message_editor: Entity<TextareaState>,
    model_input: Entity<InputState>,
    key_input: Entity<InputState>,
    url_input: Entity<InputState>,
    text_model_input: Entity<InputState>,
    vision_model_input: Entity<InputState>,
    show_key: bool,
    focus: FocusHandle,
    screenshot: Option<Screenshot>,
    preview: bool,
    capturing: bool,
    pending_upload: Option<PendingUpload>,
    notice: Option<String>,
    notice_kind: NoticeKind,
    last_notice: Option<(String, NoticeKind)>,
    notice_seq: u64,
    copied_tag: Option<String>,
    copied_seq: u64,
    last_activity: Instant,
    _timer: Task<()>,
    _input_subscriptions: Vec<Subscription>,
    _capture_job: Option<tokio::task::JoinHandle<()>>,
    _capture_receive: Option<Task<()>>,
}

impl PopTranslate {
    pub fn new(
        config: Config,
        directory: PathBuf,
        service: Service,
        runtime: tokio::runtime::Handle,
        source: String,
        tab: Tab,
        screenshot: Option<Screenshot>,
        initial_request: Option<(Request, RequestTask)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pages = std::array::from_fn(|i| {
            Page::new(
                if i == 3 {
                    config.vision_model.clone()
                } else {
                    config.model.clone()
                },
                cx,
            )
        });
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("输入问题… Enter 发送，Shift+Enter 换行")
                .auto_grow(1, 4)
                .submit_on_enter(true)
        });
        let source_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(source.clone())
                .placeholder("输入或粘贴需要翻译、解释的内容…")
                .auto_grow(4, 11)
        });
        let message_editor = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 7));
        let model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(if tab == Tab::Vision {
                    config.vision_model.clone()
                } else {
                    config.model.clone()
                })
                .placeholder("模型名称")
        });
        let key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.api_key.clone())
                .placeholder("sk-…")
                .masked(true)
        });
        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.api_url.clone())
                .placeholder("https://api.deepseek.com/chat/completions")
        });
        let text_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.model.clone())
                .placeholder("deepseek-flash")
        });
        let vision_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.vision_model.clone())
                .placeholder("deepseek-flash")
        });
        // Let the input widgets process Enter (and IME text) before submitting.
        let mut input_subscriptions = vec![
            cx.subscribe_in(
                &composer,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                        this.send(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &source_editor,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(
                        event,
                        InputEvent::PressEnter {
                            secondary: true,
                            ..
                        }
                    ) {
                        this.apply_source(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &message_editor,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(
                        event,
                        InputEvent::PressEnter {
                            secondary: true,
                            ..
                        }
                    ) {
                        this.apply_message(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &model_input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        this.commit_model(window, cx);
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            this.focus.focus(window, cx);
                            if matches!(this.tab, Tab::Translate | Tab::Explain) {
                                this.start_current(false, cx);
                            }
                        }
                        cx.notify();
                    }
                },
            ),
        ];
        for field in [
            &key_input,
            &url_input,
            &text_model_input,
            &vision_model_input,
        ] {
            input_subscriptions.push(cx.subscribe_in(
                field,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if this.show_settings && matches!(event, InputEvent::PressEnter { .. }) {
                        this.save_settings(window, cx);
                    }
                },
            ));
        }
        let theme = ThemePreset::from_id(&config.theme);
        let timer = cx.spawn(async move |weak, cx| {
            let mut next_delay = Duration::from_secs(1);
            loop {
                smol::Timer::after(next_delay).await;
                let res = weak.update(cx, |this, cx| {
                    let active_i = index(this.tab);
                    let active = &this.pages[active_i].state;
                    let waiting_first_token = active.loading
                        && if active_i < 2 {
                            active.result.is_empty()
                        } else {
                            active
                                .entries
                                .last()
                                .is_none_or(|e| e.role != "assistant" || e.content.is_empty())
                        };
                    let busy = this.pages.iter().any(|p| p.state.loading) || this.capturing;
                    if !this.pinned
                        && !busy
                        && this.last_activity.elapsed() > Duration::from_secs(180)
                    {
                        cx.quit();
                        return Duration::from_secs(1);
                    }
                    if waiting_first_token {
                        this.pulse_phase = this.pulse_phase.wrapping_add(1);
                        cx.notify();
                        Duration::from_millis(180)
                    } else {
                        if busy {
                            cx.notify();
                        }
                        Duration::from_secs(1)
                    }
                });
                match res {
                    Ok(delay) => next_delay = delay,
                    Err(_) => break,
                }
            }
        });
        let this = Self {
            show_settings: !config.has_api_key(),
            history_panel: None,
            config,
            directory,
            service,
            runtime,
            source,
            tab,
            tab_epoch: 0,
            view_epoch: 0,
            tab_rects: None,
            mode_rects: [None, None],
            pages,
            thinking: false,
            detailed: false,
            vision_detailed: false,
            source_expanded: false,
            source_overflow: false,
            source_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            editing_source: false,
            editing_message: None,
            show_help: false,
            show_theme_picker: false,
            theme,
            pulse_phase: 0,
            pinned: false,
            composer,
            composer_drafts: Default::default(),
            source_editor,
            message_editor,
            model_input,
            key_input,
            url_input,
            text_model_input,
            vision_model_input,
            show_key: false,
            focus,
            screenshot,
            preview: false,
            capturing: false,
            pending_upload: None,
            notice: None,
            notice_kind: NoticeKind::Info,
            last_notice: None,
            notice_seq: 0,
            copied_tag: None,
            copied_seq: 0,
            last_activity: Instant::now(),
            _timer: timer,
            _input_subscriptions: input_subscriptions,
            _capture_job: None,
            _capture_receive: None,
        };
        window.on_window_should_close(cx, |_, cx| {
            cx.quit();
            true
        });
        cx.defer_in(window, |this, window, cx| {
            if !this.show_settings {
                this.focus_page(window, cx);
                if let Some((request, task)) = initial_request {
                    this.start_request_with_task(request, Some(task), cx);
                } else if this.tab == Tab::Vision && this.screenshot.is_some() {
                    this.analyze_vision(cx);
                } else {
                    this.ensure_result(cx);
                }
            }
        });
        this
    }

    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    fn palette(&self) -> Palette {
        self.theme.palette()
    }

    fn select_theme(&mut self, preset: ThemePreset, show_toast: bool, cx: &mut Context<Self>) {
        if self.theme == preset {
            return;
        }
        self.theme = preset;
        self.config.theme = preset.id().into();
        apply_theme(cx, preset, None, None, false);
        if self.config.has_api_key() {
            let _ = self.config.save(&self.directory);
        }
        self.touch();
        if show_toast {
            self.show_notice(
                format!("主题已切换：{}", preset.label()),
                NoticeKind::Info,
                Some(Duration::from_millis(1600)),
                cx,
            );
        } else {
            cx.notify();
        }
    }

    fn show_notice(
        &mut self,
        message: impl Into<String>,
        kind: NoticeKind,
        auto_dismiss: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
        let text = message.into();
        self.notice_seq = self.notice_seq.wrapping_add(1);
        let seq = self.notice_seq;
        self.notice_kind = kind;
        self.last_notice = Some((text.clone(), kind));
        self.notice = Some(text);
        if let Some(delay) = auto_dismiss {
            cx.spawn(async move |weak, cx| {
                cx.background_executor().timer(delay).await;
                let _ = weak.update(cx, |this, cx| {
                    if this.notice_seq == seq {
                        this.notice = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn clear_notice(&mut self) {
        self.notice_seq = self.notice_seq.wrapping_add(1);
        self.notice = None;
    }

    fn mark_copied(&mut self, tag: impl Into<String>, cx: &mut Context<Self>) {
        self.copied_seq = self.copied_seq.wrapping_add(1);
        let seq = self.copied_seq;
        self.copied_tag = Some(tag.into());
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1600))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.copied_seq == seq {
                    this.copied_tag = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn is_copied(&self, tag: &str) -> bool {
        self.copied_tag.as_deref() == Some(tag)
    }

    fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.touch();
        if self.history_panel.is_some() {
            self.close_history(window, cx);
            return;
        }

        let history = self.service.history.clone();
        let load = cx.background_spawn(async move {
            history
                .ok_or_else(|| anyhow::anyhow!("历史记录数据库不可用"))?
                .recent()
        });
        let task = cx.spawn(async move |weak, cx| {
            let entries = load.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(panel) = &mut this.history_panel {
                    panel.entries = Some(entries);
                    cx.notify();
                }
            });
        });
        self.history_panel = Some(HistoryPanel {
            previous_focus: window.focused(cx),
            entries: None,
            selected: None,
            list_scroll: UniformListScrollHandle::new(),
            detail_scroll: ScrollHandle::new(),
            _load: task,
        });
        self.show_help = false;
        self.show_theme_picker = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn close_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.history_panel.take() {
            if let Some(focus) = panel.previous_focus {
                focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn history_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.history_panel
            && panel.selected.take().is_some()
        {
            cx.notify();
        } else {
            self.close_history(window, cx);
        }
    }

    fn switch_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.close_history(window, cx);
        if self.show_settings && self.config.has_api_key() {
            self.show_settings = false;
            if self.tab == tab {
                self.focus_page(window, cx);
                cx.notify();
                return;
            }
        }
        if self.tab == tab {
            return;
        }
        self.touch();
        self.commit_model(window, cx);
        let old_page = index(self.tab);
        if old_page >= 2 {
            self.composer_drafts[old_page - 2] = self.composer.read(cx).value().to_string();
        }
        if index(tab) >= 2 {
            let draft = self.composer_drafts[index(tab) - 2].clone();
            self.composer
                .update(cx, |s, cx| s.set_value(draft, window, cx));
        }
        if self.editing_source {
            let draft = self.source_editor.read(cx).value().trim().to_owned();
            if !draft.is_empty() && draft != self.source {
                self.source = draft;
                for page in &mut self.pages[..3] {
                    page.clear(cx);
                }
            }
        }
        self.tab = tab;
        self.tab_epoch = self.tab_epoch.wrapping_add(1);
        self.editing_source = false;
        self.editing_message = None;
        self.clear_notice();
        let m = self.pages[index(tab)].state.model.clone();
        self.model_input
            .update(cx, |s, cx| s.set_value(m, window, cx));
        self.focus_page(window, cx);
        self.ensure_result(cx);
        cx.notify();
    }

    fn focus_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.tab, Tab::Chat | Tab::Vision) {
            self.composer.update(cx, |s, cx| s.focus(window, cx));
            // Native window/root initialization can replace focus before the first
            // frame. Reassert it once the newly visible textarea has been laid out.
            let weak = cx.entity().downgrade();
            let tab = self.tab;
            window.on_next_frame(move |window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.tab == tab
                        && !this.show_settings
                        && this.history_panel.is_none()
                        && !this.editing_source
                        && this.editing_message.is_none()
                        && (this.composer.read(cx).focus_handle(cx).is_focused(window)
                            || this.focus.is_focused(window)
                            || window.focused(cx).is_none())
                    {
                        this.composer.update(cx, |s, cx| s.focus(window, cx));
                    }
                });
            });
        } else {
            self.focus.focus(window, cx);
        }
    }

    fn ensure_result(&mut self, cx: &mut Context<Self>) {
        if matches!(self.tab, Tab::Translate | Tab::Explain) && !self.source.is_empty() {
            let p = &self.pages[index(self.tab)].state;
            if !p.loading && p.result.is_empty() && p.error.is_none() {
                self.start_current(false, cx);
            }
        }
    }

    fn request(&self, tab: Tab) -> Request {
        Request {
            tab,
            source: self.source.clone(),
            translated: self.pages[0].state.result.clone(),
            explanation: self.pages[1].state.result.clone(),
            vision_result: self.pages[3].state.result.clone(),
            model: self.pages[index(tab)].state.model.clone(),
            thinking: self.thinking && tab != Tab::Vision,
            detailed: if tab == Tab::Vision {
                self.vision_detailed
            } else {
                self.detailed
            },
            include_context: self.pages[index(tab)].state.include_context,
            image: self.screenshot.clone(),
            ..Request::default()
        }
    }

    fn start_current(&mut self, regenerate: bool, cx: &mut Context<Self>) {
        if !self.config.has_api_key() {
            self.show_settings = true;
            self.view_epoch = self.view_epoch.wrapping_add(1);
            cx.notify();
            return;
        }
        if matches!(self.tab, Tab::Translate | Tab::Explain) {
            if self.source.trim().is_empty() {
                return;
            }
            let mut r = self.request(self.tab);
            r.use_cache = !regenerate;
            self.start_request(r, cx);
        } else if self.tab == Tab::Vision && self.pages[3].state.last_user().is_none() {
            self.analyze_vision(cx);
        } else {
            self.regenerate(cx);
        }
    }

    fn start_request(&mut self, r: Request, cx: &mut Context<Self>) {
        self.start_request_with_task(r, None, cx);
    }

    fn start_request_with_task(
        &mut self,
        r: Request,
        task: Option<RequestTask>,
        cx: &mut Context<Self>,
    ) {
        self.submit_request(r, RequestAction::None, task, cx);
    }

    fn submit_request(
        &mut self,
        request: Request,
        action: RequestAction,
        task: Option<RequestTask>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pending_upload.is_some() {
            return false;
        }
        self.touch();
        let characters = match request.upload_text_chars() {
            Ok(characters) => characters,
            Err(error) => {
                self.show_notice(error.to_string(), NoticeKind::Error, None, cx);
                return false;
            }
        };
        if characters > Request::TEXT_CONFIRMATION_LIMIT {
            // Long startup requests must reach this gate before Service::start.
            debug_assert!(task.is_none());
            self.pending_upload = Some(PendingUpload {
                request,
                action,
                characters,
            });
            cx.notify();
            return false;
        }
        self.launch_request(request, action, task, cx);
        true
    }

    fn confirm_upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_upload.take() else {
            return;
        };
        if matches!(pending.action, RequestAction::Send) {
            self.composer
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.launch_request(pending.request, pending.action, None, cx);
        self.focus_page(window, cx);
    }

    fn cancel_upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_upload = None;
        self.touch();
        if self.editing_message.is_some() {
            self.message_editor.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    fn launch_request(
        &mut self,
        r: Request,
        action: RequestAction,
        task: Option<RequestTask>,
        cx: &mut Context<Self>,
    ) {
        self.touch();
        let i = index(r.tab);
        let conversation = i >= 2;
        self.pages[i].cancel();
        match action {
            RequestAction::None => {}
            RequestAction::Send => self.pages[i]
                .state
                .entries
                .push(Entry::user(r.input.clone())),
            RequestAction::Replay(n) => {
                self.pages[i].state.replay_from(n, Some(r.input.clone()));
                self.pages[i].rows.truncate(n);
                self.editing_message = None;
            }
        }
        let id = self.pages[i].state.begin(conversation);
        self.pages[i].reason_expanded = self.thinking;
        if i != 0 {
            self.pages[i].body.update(cx, |s, cx| s.set_text("", cx));
        }
        self.pages[i].reason.update(cx, |s, cx| s.set_text("", cx));
        self.pages[i].sync_rows(cx);
        if conversation {
            // Locate the new reply once after layout, even if a fast/cached
            // response arrives before the first frame. Never follow its end.
            self.pages[i].pending_reply_scroll = self.pages[i].rows.len().checked_sub(1);
        } else {
            self.pages[i].scroll.set_offset(Point::default());
        }
        let task =
            task.unwrap_or_else(|| self.service.start(self.config.clone(), r, &self.runtime));
        let rx = task.events();
        self.pages[i].job = Some(task);
        self.pages[i].receive = Some(cx.spawn(async move |weak, cx| {
            while let Ok(first) = rx.recv().await {
                let (batch, terminal) = coalesce_events(first, &rx);
                if weak
                    .update(cx, |this, cx| this.on_events(i, id, batch, cx))
                    .is_err()
                    || terminal
                {
                    break;
                }
            }
        }));
        cx.notify();
    }

    #[cfg(all(test, feature = "ui-tests"))]
    fn on_event(&mut self, i: usize, id: u64, event: Event, cx: &mut Context<Self>) {
        self.on_events(i, id, vec![event], cx);
    }

    fn on_events(&mut self, i: usize, id: u64, events: Vec<Event>, cx: &mut Context<Self>) {
        let p = &mut self.pages[i];
        let mut applied = false;
        for event in events {
            if !p.state.apply(id, &event) {
                continue;
            }
            applied = true;
            match &event {
                Event::Delta(s) => {
                    // Translate renders plain SelectableText directly from state.result;
                    // skip background Markdown parsing on tab 0.
                    if i != 0 {
                        p.body.update(cx, |v, cx| v.push_str(s, cx));
                    }
                    if let Some(row) = p.rows.last() {
                        row.body.update(cx, |v, cx| v.push_str(s, cx));
                    }
                }
                Event::Reasoning(s) => {
                    p.reason.update(cx, |v, cx| v.push_str(s, cx));
                    p.reason_expanded = true;
                    if let Some(row) = p.rows.last() {
                        row.reason.update(cx, |v, cx| v.push_str(s, cx));
                    }
                }
                Event::Done | Event::Error(_) => {
                    p.reason_expanded = false;
                    p.rows.truncate(p.state.entries.len());
                    if p.pending_reply_scroll.is_some_and(|n| n >= p.rows.len()) {
                        p.pending_reply_scroll = None;
                    }
                    p.job = None;
                }
                _ => {}
            }
        }
        if !applied {
            return;
        }
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_model(window, cx);
        if !matches!(self.tab, Tab::Chat | Tab::Vision) {
            return;
        }
        let input = self.composer.read(cx).value().trim().to_string();
        if input.is_empty() {
            return;
        }
        if self.tab == Tab::Vision && self.screenshot.is_none() {
            self.show_notice(
                "请先截图，再围绕截图提问",
                NoticeKind::Info,
                Some(Duration::from_millis(2600)),
                cx,
            );
            return;
        }
        let i = index(self.tab);
        let mut r = self.request(self.tab);
        r.input = input;
        r.history = self.pages[i].state.history();
        if self.submit_request(r, RequestAction::Send, None, cx) {
            self.composer
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    fn regenerate(&mut self, cx: &mut Context<Self>) {
        let i = index(self.tab);
        if i < 2 {
            self.start_current(true, cx);
            return;
        }
        if let Some(u) = self.pages[i].state.last_user() {
            if let Some((history, input)) = self.pages[i].state.replay_request(u, None) {
                let mut r = self.request(self.tab);
                r.history = history;
                r.input = input;
                self.submit_request(r, RequestAction::Replay(u), None, cx);
            }
        } else if self.tab == Tab::Vision {
            self.analyze_vision(cx);
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.pages[index(self.tab)].cancel();
        self.touch();
        cx.notify();
    }

    fn edit_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.source_editor.update(cx, |s, cx| {
            s.set_value(self.source.clone(), window, cx);
            s.focus(window, cx);
        });
        self.editing_source = true;
        self.view_epoch = self.view_epoch.wrapping_add(1);
        self.touch();
        cx.notify();
    }

    fn apply_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.source_editor.read(cx).value().trim().to_owned();
        if s.is_empty() {
            self.show_notice(
                "请输入原文",
                NoticeKind::Error,
                Some(Duration::from_millis(2800)),
                cx,
            );
            return;
        }
        self.source = s;
        for p in &mut self.pages[..3] {
            p.clear(cx);
        }
        self.editing_source = false;
        self.focus.focus(window, cx);
        self.start_current(false, cx);
    }

    fn edit_message(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.pages[index(self.tab)].state.entries[i].content.clone();
        self.message_editor.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        self.editing_message = Some((self.tab, i));
        cx.notify();
    }

    fn apply_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, n)) = self.editing_message else {
            return;
        };
        let text = self.message_editor.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let i = index(tab);
        if let Some((history, input)) = self.pages[i].state.replay_request(n, Some(&text)) {
            let mut r = self.request(tab);
            r.history = history;
            r.input = input;
            if self.submit_request(r, RequestAction::Replay(n), None, cx) {
                self.focus.focus(window, cx);
            }
        }
    }

    fn clear_context(&mut self, cx: &mut Context<Self>) {
        // A fresh chat must not regain source, translation, explanation or vision context.
        for p in &mut self.pages {
            p.clear(cx);
        }
        self.pages[2].state.include_context = false;
        self.pages[3].state.include_context = false;
        self.editing_message = None;
        self.touch();
        self.show_notice(
            "已清空全部对话与上下文",
            NoticeKind::Info,
            Some(Duration::from_millis(2200)),
            cx,
        );
    }

    fn commit_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.model_input.read(cx).value().trim().to_owned();
        let i = index(self.tab);
        if value.is_empty() {
            let m = self.pages[i].state.model.clone();
            self.model_input
                .update(cx, |s, cx| s.set_value(m, window, cx));
        } else if self.pages[i].state.model != value {
            self.pages[i].cancel();
            self.pages[i].state.model = value;
        }
    }

    fn toggle_thinking(&mut self, cx: &mut Context<Self>) {
        self.thinking = !self.thinking;
        self.touch();
        let i = index(self.tab);
        if self.pages[i].state.loading {
            self.pages[i].cancel();
            if i < 2 {
                self.start_current(true, cx);
            }
        }
        cx.notify();
    }

    fn copy(&mut self, text: String, tag: impl Into<String>, cx: &mut Context<Self>) {
        self.touch();
        let tag = tag.into();
        let job = self
            .runtime
            .spawn(async move { desktop::copy_text(&text).await });
        cx.spawn(async move |weak, cx| {
            let (message, kind, ok) = match job.await {
                Ok(Ok(())) => ("已复制到剪贴板".into(), NoticeKind::Success, true),
                Ok(Err(e)) => (e.to_string(), NoticeKind::Error, false),
                Err(_) => ("复制已取消".into(), NoticeKind::Info, false),
            };
            let _ = weak.update(cx, |this, cx| {
                if ok {
                    this.mark_copied(tag, cx);
                }
                this.show_notice(message, kind, Some(Duration::from_millis(2000)), cx);
            });
        })
        .detach();
    }

    fn search(&self) {
        let url = desktop::search_url(&self.source);
        self.runtime.spawn(async move {
            let _ = desktop::open_url(&url).await;
        });
    }

    fn pin(&mut self, cx: &mut Context<Self>) {
        self.pinned = !self.pinned;
        self.touch();
        let pinned = self.pinned;
        let job = self
            .runtime
            .spawn(async move { desktop::kde_keep_above(pinned).await });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, |this, cx| {
                let message = if matches!(result, Ok(Ok(()))) {
                    if pinned {
                        "窗口已置顶"
                    } else {
                        "已取消置顶"
                    }
                } else if pinned {
                    "窗口将保持打开 · 当前桌面未启用 KDE 置顶"
                } else {
                    "已恢复自动关闭"
                };
                this.show_notice(
                    message,
                    NoticeKind::Info,
                    Some(Duration::from_millis(2400)),
                    cx,
                );
            });
        })
        .detach();
        cx.notify();
    }

    fn analyze_vision(&mut self, cx: &mut Context<Self>) {
        if self.screenshot.is_none() {
            return;
        }
        self.pages[3].clear(cx);
        let mut r = self.request(Tab::Vision);
        r.first_vision = true;
        self.start_request(r, cx);
    }

    fn capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capturing {
            return;
        }
        self.pages[3].cancel();
        self.capturing = true;
        self.touch();
        self.show_notice("请框选截图区域，Esc 取消", NoticeKind::Info, None, cx);
        window.minimize_window();
        let (tx, rx) = async_channel::bounded(1);
        self._capture_job = Some(self.runtime.spawn(async move {
            let r = desktop::capture_screenshot().await;
            let _ = tx.send(r).await;
        }));
        self._capture_receive = Some(cx.spawn_in(window, async move |weak, cx| {
            if let Ok(result) = rx.recv().await {
                let _ = weak.update_in(cx, |this, window, cx| {
                    window.activate_window();
                    this.capturing = false;
                    this._capture_job = None;
                    match result {
                        Ok(Some(shot)) => {
                            this.set_screenshot(Some(shot), window, cx);
                            this.preview = false;
                            this.pages[3].state.include_context = true;
                            this.clear_notice();
                            this.analyze_vision(cx);
                        }
                        Ok(None) => this.show_notice(
                            "已取消截图",
                            NoticeKind::Info,
                            Some(Duration::from_millis(2000)),
                            cx,
                        ),
                        Err(e) => this.show_notice(
                            e.to_string(),
                            NoticeKind::Error,
                            Some(Duration::from_millis(4000)),
                            cx,
                        ),
                    }
                    cx.notify();
                });
            }
        }));
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = Config {
            api_key: self.key_input.read(cx).value().trim().into(),
            api_url: self.url_input.read(cx).value().trim().into(),
            model: self.text_model_input.read(cx).value().trim().into(),
            vision_model: self.vision_model_input.read(cx).value().trim().into(),
            timeout: self.config.timeout,
            theme: self.theme.id().into(),
        };
        match config.save(&self.directory) {
            Ok(()) => {
                for (i, p) in self.pages.iter_mut().enumerate() {
                    p.cancel();
                    p.state.model = if i == 3 {
                        config.vision_model.clone()
                    } else {
                        config.model.clone()
                    };
                }
                self.config = config;
                self.show_settings = false;
                let m = self.pages[index(self.tab)].state.model.clone();
                self.model_input
                    .update(cx, |s, cx| s.set_value(m, window, cx));
                self.focus_page(window, cx);
                if self.tab == Tab::Vision
                    && self.screenshot.is_some()
                    && self.pages[3].state.entries.is_empty()
                {
                    self.analyze_vision(cx);
                } else {
                    self.ensure_result(cx);
                }
                self.show_notice(
                    "配置已保存",
                    NoticeKind::Success,
                    Some(Duration::from_millis(2200)),
                    cx,
                );
            }
            Err(e) => self.show_notice(
                e.to_string(),
                NoticeKind::Error,
                Some(Duration::from_millis(4200)),
                cx,
            ),
        }
        self.touch();
    }

    fn input_focused(&self, window: &Window, cx: &App) -> bool {
        // The component registry updates during rendering. Check the actual focus
        // handles so rapid typing immediately after a tab switch is protected too.
        [
            self.composer.read(cx).focus_handle(cx),
            self.source_editor.read(cx).focus_handle(cx),
            self.message_editor.read(cx).focus_handle(cx),
            self.model_input.read(cx).focus_handle(cx),
            self.key_input.read(cx).focus_handle(cx),
            self.url_input.read(cx).focus_handle(cx),
            self.text_model_input.read(cx).focus_handle(cx),
            self.vision_model_input.read(cx).focus_handle(cx),
        ]
        .iter()
        .any(|handle| handle.is_focused(window))
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.touch();
        let k = event.keystroke.key.as_str();
        let modifiers = &event.keystroke.modifiers;
        if self.pending_upload.is_some() {
            if k == "escape" {
                self.cancel_upload(window, cx);
            } else if k == "enter"
                && !modifiers.shift
                && !modifiers.control
                && !modifiers.alt
                && !modifiers.platform
            {
                // The upload gate must not require the mouse: plain Enter
                // confirms the pending request just like the primary button.
                self.confirm_upload(window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        if self.history_panel.is_some() {
            if k == "escape" {
                self.history_back(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        if k == "escape" {
            if self.capturing {
                return;
            }
            if self.pages[index(self.tab)].state.loading {
                self.stop(cx);
            } else if self.editing_message.is_some() {
                self.editing_message = None;
                self.focus.focus(window, cx);
            } else if self.editing_source {
                self.editing_source = false;
                self.focus.focus(window, cx);
            } else if self.show_theme_picker {
                self.show_theme_picker = false;
            } else if self.show_help {
                self.show_help = false;
            } else if self.show_settings && self.config.has_api_key() {
                self.show_settings = false;
                self.focus_page(window, cx);
            } else if self.input_focused(window, cx) {
                self.focus.focus(window, cx);
            } else {
                cx.quit();
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if k == "enter"
            && !self.input_focused(window, cx)
            && !self.show_settings
            && matches!(self.tab, Tab::Chat | Tab::Vision)
            && !self.editing_source
            && self.editing_message.is_none()
            && !modifiers.shift
        {
            self.send(window, cx);
            cx.stop_propagation();
            return;
        }
        if self.input_focused(window, cx)
            || modifiers.control
            || modifiers.alt
            || modifiers.platform
        {
            return;
        }
        match k {
            "s" => self.switch_tab(Tab::Translate, window, cx),
            "w" => self.switch_tab(Tab::Explain, window, cx),
            "c" => self.switch_tab(Tab::Chat, window, cx),
            "v" => self.switch_tab(Tab::Vision, window, cx),
            "e" => self.edit_source(window, cx),
            "r" => {
                self.commit_model(window, cx);
                self.start_current(true, cx);
            }
            "y" => {
                let s = self.pages[index(self.tab)].state.result.clone();
                if !s.is_empty() {
                    self.copy(s, "result", cx);
                }
            }
            "f" => self.search(),
            "p" => self.pin(cx),
            "t" => self.toggle_thinking(cx),
            "x" if matches!(self.tab, Tab::Chat | Tab::Vision) => {
                let p = &mut self.pages[index(self.tab)];
                p.state.include_context = !p.state.include_context;
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn set_screenshot(&mut self, shot: Option<Screenshot>, window: &mut Window, cx: &mut App) {
        if let Some(previous) = self.screenshot.take() {
            screenshot_preview::release(&previous.path, window, cx);
        }
        self.screenshot = shot;
    }
}

impl Drop for PopTranslate {
    fn drop(&mut self) {
        if let Some(job) = self._capture_job.take() {
            job.abort();
        }
    }
}

fn coalesce_events(first: Event, rx: &async_channel::Receiver<Event>) -> (Vec<Event>, bool) {
    let mut batch = Vec::with_capacity(4);
    let mut terminal = matches!(first, Event::Done | Event::Error(_));
    batch.push(first);
    while !terminal {
        match rx.try_recv() {
            Ok(ev) => {
                if matches!(ev, Event::Done | Event::Error(_)) {
                    terminal = true;
                }
                match (batch.last_mut(), ev) {
                    (Some(Event::Delta(prev)), Event::Delta(next)) => prev.push_str(&next),
                    (Some(Event::Reasoning(prev)), Event::Reasoning(next)) => prev.push_str(&next),
                    (_, other) => batch.push(other),
                }
            }
            Err(_) => break,
        }
    }
    (batch, terminal)
}

// ── View Rendering ──────────────────────────────────────────────────────────

impl PopTranslate {
    fn header(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let narrow = window.viewport_size().width < px(600.);
        let show_history = self.history_panel.is_some();
        let active_ix = index(self.tab);
        let pill = self.tab_rects.map(|rects| {
            let (target_left, target_width) = rects[active_ix];
            (
                spring("header-tab-left", target_left, spring_pill(), window, cx),
                spring("header-tab-width", target_width, spring_pill(), window, cx),
            )
        });
        let has_rects = pill.is_some();
        let weak = cx.entity().downgrade();

        div()
            .flex()
            .items_center()
            .gap(if narrow { px(5.) } else { px(8.) })
            .h(px(50.))
            .px(if narrow { px(8.) } else { px(12.) })
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.chrome))
            // Brand emblem & drag anchor
            .child(
                div()
                    .id("drag-handle")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(30.))
                    .h(px(30.))
                    .rounded(px(8.))
                    .bg(rgb(p.accent_soft))
                    .border_1()
                    .border_color(rgb(p.accent_line))
                    .flex_shrink_0()
                    .cursor_move()
                    .tooltip(tooltip_with_key("拖动窗口", None))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(
                        Icon::new(IconName::Languages)
                            .size(px(16.5))
                            .text_color(rgb(p.accent)),
                    ),
            )
            // Spring-animated segmented tab pill bar
            .child(
                div()
                    .p(px(3.))
                    .rounded(px(10.))
                    .bg(rgb(p.canvas))
                    .border_1()
                    .border_color(rgb(p.line))
                    .flex_shrink_0()
                    .when(self.show_settings || show_history, |d| d.opacity(0.68))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .when(!self.show_settings && !show_history, |d| {
                                d.when_some(pill, |d, (pill_left, pill_width)| {
                                    d.when(pill_width > px(0.), |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .bottom_0()
                                                .left(pill_left)
                                                .w(pill_width)
                                                .rounded(px(7.))
                                                .bg(rgb(p.surface))
                                                .border_1()
                                                .border_color(rgb(p.accent_line)),
                                        )
                                    })
                                })
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .on_children_prepainted(move |bounds, _, cx| {
                                        if bounds.len() == 4 {
                                            let origin = bounds[0].origin.x;
                                            let measured = [
                                                (bounds[0].origin.x - origin, bounds[0].size.width),
                                                (bounds[1].origin.x - origin, bounds[1].size.width),
                                                (bounds[2].origin.x - origin, bounds[2].size.width),
                                                (bounds[3].origin.x - origin, bounds[3].size.width),
                                            ];
                                            let _ = weak.update(cx, |this, cx| {
                                                let changed = match this.tab_rects {
                                                    None => true,
                                                    Some(prev) => prev
                                                        .iter()
                                                        .zip(measured.iter())
                                                        .any(|((pl, pw), (ml, mw))| {
                                                            (*pl - *ml).abs() > px(0.5)
                                                                || (*pw - *mw).abs() > px(0.5)
                                                        }),
                                                };
                                                if changed {
                                                    this.tab_rects = Some(measured);
                                                    cx.notify();
                                                }
                                            });
                                        }
                                    })
                                    .children(TABS.into_iter().enumerate().map(|(n, tab)| {
                                        let active = !self.show_settings && self.tab == tab;
                                        let bg_busy = !active && self.pages[n].state.loading;
                                        let fg = if active { p.accent } else { p.ink_soft };
                                        div()
                                            .id(("tab", n))
                                            .test_support()
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .gap(px(5.))
                                            .h(px(30.))
                                            .px(if narrow { px(5.) } else { px(11.) })
                                            .rounded(px(7.))
                                            .when(active && !has_rects && !show_history, |d| {
                                                d.bg(rgb(p.surface))
                                                    .border_1()
                                                    .border_color(rgb(p.accent_line))
                                            })
                                            .text_color(rgb(fg))
                                            .text_size(px(12.))
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .cursor_pointer()
                                            .when(!active, |d| {
                                                d.hover(move |s| {
                                                    s.bg(hsla(p.hue, 0.28, 0.48, 0.10))
                                                        .text_color(rgb(p.ink))
                                                })
                                            })
                                            .tooltip(tooltip_with_key(
                                                tab.label(),
                                                Some(tab_shortcut(tab)),
                                            ))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.switch_tab(tab, window, cx)
                                            }))
                                            .when(!narrow, |d| {
                                                d.child(
                                                    Icon::new(tab_icon(tab))
                                                        .size(px(15.))
                                                        .text_color(rgb(fg)),
                                                )
                                            })
                                            .child(tab.label())
                                            .when(bg_busy, |d| {
                                                d.child(
                                                    div()
                                                        .absolute()
                                                        .top(px(4.))
                                                        .right(px(4.))
                                                        .w(px(5.))
                                                        .h(px(5.))
                                                        .rounded_full()
                                                        .bg(rgb(p.accent)),
                                                )
                                            })
                                    })),
                            ),
                    ),
            )
            // Draggable spacer
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w(px(4.))
                    .cursor_move()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()),
            )
            // Right utility icons
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .flex_shrink_0()
                    .when(!narrow, |d| {
                        d.child(
                            header_icon_btn(
                                p,
                                "theme-picker",
                                IconName::Palette,
                                self.show_theme_picker,
                                false,
                            )
                            .tooltip(tooltip_with_key("切换主题配色", None))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_history(window, cx);
                                this.show_theme_picker = !this.show_theme_picker;
                                if this.show_theme_picker {
                                    this.show_help = false;
                                }
                                this.touch();
                                cx.notify();
                            }))
                            .test_support(),
                        )
                    })
                    .child(
                        header_icon_btn(p, "pin", IconName::Pin, self.pinned, false)
                            .tooltip(tooltip_with_key(
                                if self.pinned {
                                    "取消固定"
                                } else {
                                    "固定窗口"
                                },
                                Some("p"),
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.pin(cx)))
                            .test_support(),
                    )
                    .child(
                        header_icon_btn(p, "history", IconName::Clock, show_history, false)
                            .tooltip(tooltip_with_key("历史记录", None))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_history(window, cx);
                            }))
                            .test_support(),
                    )
                    .child(
                        header_icon_btn(
                            p,
                            "settings",
                            IconName::Settings,
                            self.show_settings && !show_history,
                            false,
                        )
                        .tooltip(tooltip_with_key("设置", None))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let was_browsing = this.history_panel.is_some();
                            this.close_history(window, cx);
                            this.show_settings = was_browsing || !this.show_settings;
                            if this.show_settings {
                                this.show_theme_picker = false;
                                this.view_epoch = this.view_epoch.wrapping_add(1);
                                this.key_input.update(cx, |s, cx| s.focus(window, cx));
                            } else {
                                this.focus_page(window, cx);
                            }
                            this.touch();
                            cx.notify();
                        }))
                        .test_support(),
                    )
                    .child(
                        header_icon_btn(p, "help", IconName::Keyboard, self.show_help, false)
                            .tooltip(tooltip_with_key("快捷键", None))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_history(window, cx);
                                this.show_help = !this.show_help;
                                if this.show_help {
                                    this.show_theme_picker = false;
                                }
                                this.touch();
                                cx.notify();
                            }))
                            .test_support(),
                    )
                    .child(div().w(px(1.)).h(px(16.)).mx(px(3.)).bg(rgb(p.line)))
                    .child(
                        header_icon_btn(p, "close", IconName::X, false, true)
                            .tooltip(tooltip_with_key("关闭", Some("escape")))
                            .on_click(|_, _, cx| cx.quit())
                            .test_support(),
                    ),
            )
    }

    fn theme_drawer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let presence = Presence::new("theme-drawer", self.show_theme_picker)
            .transition(Transition::new(Duration::from_millis(180)).easing(Easing::EaseOut))
            .sample(window, cx);
        div()
            .w_full()
            .flex_shrink_0()
            .when(presence.should_render(), |d| {
                let prog = presence.progress.clamp(0., 1.);
                let content = div()
                    .w_full()
                    .px_4()
                    .py(px(10.))
                    .bg(rgb(p.chrome))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .opacity(prog)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .pr(px(4.))
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.muted))
                            .child(
                                Icon::new(IconName::Palette)
                                    .size(px(14.5))
                                    .text_color(rgb(p.accent)),
                            )
                            .child("主题"),
                    )
                    .children(THEME_PRESETS.into_iter().enumerate().map(|(idx, preset)| {
                        theme_chip(("theme-opt", idx), preset, self.theme == preset, p)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_theme(preset, true, cx);
                            }))
                            .test_support()
                    }))
                    .into_any_element();
                d.child(MotionReveal::new("theme-reveal", prog, content))
            })
    }

    fn help_drawer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let presence = Presence::new("help-drawer", self.show_help)
            .transition(Transition::new(Duration::from_millis(200)).easing(Easing::EaseOut))
            .sample(window, cx);
        div()
            .w_full()
            .flex_shrink_0()
            .when(presence.should_render(), |d| {
                let prog = presence.progress.clamp(0., 1.);
                let content = div()
                    .w_full()
                    .px_4()
                    .py_3()
                    .bg(rgb(p.chrome))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .opacity(prog)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(12.))
                            .gap_y(px(6.))
                            .child(shortcut_item(p, "S", "翻译"))
                            .child(shortcut_item(p, "W", "解释"))
                            .child(shortcut_item(p, "C", "对话"))
                            .child(shortcut_item(p, "V", "识图"))
                            .child(shortcut_item(p, "E", "编辑"))
                            .child(shortcut_item(p, "R", "重生成"))
                            .child(shortcut_item(p, "Y", "复制"))
                            .child(shortcut_item(p, "F", "搜索"))
                            .child(shortcut_item(p, "T", "思考"))
                            .child(shortcut_item(p, "X", "上下文"))
                            .child(shortcut_item(p, "P", "固定"))
                            .child(shortcut_item(p, "Esc", "停止/关闭")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(p.muted))
                            .child(Icon::new(IconName::Info).size(px(14.)).text_color(rgb(p.muted)))
                            .child(
                                "输入框聚焦时自动暂停单键快捷键 · Ctrl+Enter 应用编辑 · 3 分钟无操作自动关闭",
                            ),
                    )
                    .into_any_element();
                d.child(MotionReveal::new("help-reveal", prog, content))
            })
    }

    fn notice_overlay(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let presence = Presence::new("notice-toast", self.notice.is_some())
            .transition(Transition::new(Duration::from_millis(180)).easing(Easing::EaseOut))
            .sample(window, cx);
        let displayed = self
            .notice
            .as_ref()
            .map(|text| (text.clone(), self.notice_kind))
            .or_else(|| self.last_notice.clone());

        div()
            .absolute()
            .top(px(58.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .px_4()
            .when(presence.should_render(), |d| {
                d.when_some(displayed, |d, (text, kind)| {
                    let prog = presence.progress.clamp(0., 1.);
                    let (bg_col, border_col, fg_col, icon) = match kind {
                        NoticeKind::Success => {
                            (SUCCESS_SOFT, SUCCESS_LINE, SUCCESS, IconName::Check)
                        }
                        NoticeKind::Error => {
                            (DANGER_SOFT, DANGER_LINE, DANGER, IconName::CircleAlert)
                        }
                        NoticeKind::Info => (p.surface, p.accent_line, p.accent, IconName::Info),
                    };
                    d.child(
                        div()
                            .id("notice-pill")
                            .mt(px(-8. * (1. - prog)))
                            .opacity(prog)
                            .max_w(px(480.))
                            .px(px(14.))
                            .py(px(7.))
                            .rounded_full()
                            .bg(rgb(bg_col))
                            .border_1()
                            .border_color(rgb(border_col))
                            .shadow(toast_shadow(p, prog))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_notice();
                                cx.notify();
                            }))
                            .child(Icon::new(icon).size(px(15.)).text_color(rgb(fg_col)))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(fg_col))
                                    .child(text),
                            ),
                    )
                })
            })
    }

    fn upload_confirmation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        div().id("upload-confirmation").test_support().when_some(self.pending_upload.as_ref(), |d, pending| {
            d.absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .right_0()
                .occlude()
                .bg(rgba(0x15101e88))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    div()
                        .id("upload-confirmation-card")
                        .test_support()
                        .w_full()
                        .max_w(px(440.))
                        .p_5()
                        .rounded(px(14.))
                        .bg(rgb(p.surface))
                        .border_1()
                        .border_color(rgb(p.accent_line))
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .child("确认发送长文本"),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(rgb(p.ink_soft))
                                .child(format!(
                                    "即将向模型发送 {} 字（含上下文及对话历史），超过 {} 字。确认后才会上传。按 Enter 确认，Esc 取消。",
                                    pending.characters, Request::TEXT_CONFIRMATION_LIMIT
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .items_center()
                                .gap_2()
                                .child(
                                    quiet_action_pill(p, "upload-cancel", IconName::X, Some("取消"), false, false, false)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.cancel_upload(window, cx);
                                        }))
                                        .test_support(),
                                )
                                .child(
                                    primary_pill_btn(p, "upload-confirm", IconName::Check, "确认发送", false)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.confirm_upload(window, cx);
                                        }))
                                        .test_support(),
                                ),
                        ),
                )
        })
    }

    fn thinking_panel(
        &self,
        id_prefix: &'static str,
        key: usize,
        reasoning_entity: &Entity<TextViewState>,
        expanded: bool,
        streaming_reasoning: bool,
        char_count: usize,
        on_toggle: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        let progress = spring(
            ElementId::from((id_prefix, key)),
            if expanded { 1.0f32 } else { 0.0f32 },
            spring_reveal(),
            window,
            cx,
        );
        let body = div()
            .w_full()
            .pt(px(8.))
            .mt(px(7.))
            .border_t_1()
            .border_color(rgb(p.line_soft))
            .opacity(progress.clamp(0., 1.))
            .child(
                div()
                    .w_full()
                    .border_l_2()
                    .border_color(rgb(p.accent_line))
                    .pl(px(11.))
                    .child(
                        TextView::new(reasoning_entity)
                            .selectable(true)
                            .style(markdown_style(p))
                            .text_size(px(13.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgb(p.ink_soft)),
                    ),
            )
            .into_any_element();

        div()
            .w_full()
            .px(px(13.))
            .py(px(9.))
            .rounded(px(10.))
            .bg(rgb(p.source_bg))
            .border_1()
            .border_color(rgb(p.line))
            .hover(move |s| s.border_color(rgb(p.accent_line)))
            .flex()
            .flex_col()
            .child(
                div()
                    .id((id_prefix, key))
                    .test_support()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .cursor_pointer()
                    .on_click(cx.listener(on_toggle))
                    .child(
                        Icon::new(IconName::Brain)
                            .size(px(15.5))
                            .text_color(rgb(p.accent)),
                    )
                    .when(streaming_reasoning, |d| {
                        d.child(live_dot(p.accent, pulse_opacity(self.pulse_phase)))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(p.accent))
                                    .child("正在深度思考…"),
                            )
                    })
                    .when(!streaming_reasoning, |d| {
                        d.child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.ink))
                                .child("思考过程"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.muted))
                                .child(format!("{char_count} 字")),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .size(px(15.))
                            .text_color(rgb(p.ink_soft))
                            .rotate(percentage(0.25 * progress)),
                    ),
            )
            .child(MotionReveal::new((id_prefix, key + 10_000), progress, body))
    }

    fn source_block(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let weak = cx.entity().downgrade();
        let measured_source = self.source.clone();
        let expanded_height = px((window.viewport_size().height.as_f32() * 0.25).min(140.));
        // Keep a full output line visible even at the minimum window height.
        let preview_lines = if window.viewport_size().height < px(340.) {
            1.
        } else if window.viewport_size().height < px(420.) {
            2.
        } else {
            3.
        };
        let collapsed_height = px(SOURCE_LINE_HEIGHT * preview_lines);
        let target_height = if self.source_expanded {
            expanded_height
        } else {
            collapsed_height
        };
        let animated_max_h = spring(
            "source-max-height",
            target_height,
            spring_reveal(),
            window,
            cx,
        );
        let chevron_rot = spring(
            "source-chevron",
            if self.source_expanded { 1.0f32 } else { 0.0f32 },
            spring_reveal(),
            window,
            cx,
        );
        let char_count = self.source.chars().count();
        let source_copied = self.is_copied("source");

        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px_5()
            .py(px(12.))
            .bg(rgb(p.source_bg))
            .border_b_1()
            .border_color(rgb(p.line))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.muted))
                                    .child("原文"),
                            )
                            .when(char_count > 0, |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(rgb(p.faint))
                                        .child(format!("{char_count} 字")),
                                )
                            }),
                    )
                    .when(self.source_overflow || self.source_expanded, |d| {
                        d.child(
                            div()
                                .id("expand-source")
                                .test_support()
                                .flex()
                                .items_center()
                                .gap(px(3.5))
                                .h(px(28.))
                                .px(px(8.))
                                .rounded(px(7.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(p.ink_soft))
                                .cursor_pointer()
                                .hover(move |s| s.bg(rgb(p.canvas)).text_color(rgb(p.ink)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.source_expanded = !this.source_expanded;
                                    cx.notify();
                                }))
                                .child(if self.source_expanded {
                                    "收起"
                                } else {
                                    "展开"
                                })
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(px(14.))
                                        .text_color(rgb(p.ink_soft))
                                        .rotate(percentage(0.5 * chevron_rot)),
                                ),
                        )
                    })
                    .child(
                        quiet_action_pill(
                            p,
                            "copy-source",
                            if source_copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            },
                            None,
                            false,
                            source_copied,
                            self.source.is_empty(),
                        )
                        .tooltip(tooltip_with_key("复制原文", None))
                        .when(!self.source.is_empty(), |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.copy(this.source.clone(), "source", cx)
                            }))
                        }),
                    )
                    .child(
                        quiet_action_pill(
                            p,
                            "search-source",
                            IconName::Search,
                            None,
                            false,
                            false,
                            self.source.is_empty(),
                        )
                        .tooltip(tooltip_with_key("联网搜索", Some("f")))
                        .when(!self.source.is_empty(), |d| {
                            d.on_click(cx.listener(|this, _, _, _| this.search()))
                        }),
                    )
                    .child(
                        quiet_action_pill(
                            p,
                            "edit-source",
                            IconName::Pencil,
                            None,
                            false,
                            false,
                            false,
                        )
                        .tooltip(tooltip_with_key("编辑原文", Some("e")))
                        .on_click(cx.listener(|this, _, window, cx| this.edit_source(window, cx)))
                        .test_support(),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(
                        div()
                            .on_children_prepainted(move |bounds, _, cx| {
                                let overflow = bounds
                                    .first()
                                    .is_some_and(|b| b.size.height > collapsed_height + px(0.5));
                                let _ = weak.update(cx, |this, cx| {
                                    if this.source == measured_source
                                        && this.source_overflow != overflow
                                    {
                                        this.source_overflow = overflow;
                                        cx.notify();
                                    }
                                });
                            })
                            .id("source-preview")
                            .test_support()
                            .text_size(px(SOURCE_FONT_SIZE))
                            .line_height(px(SOURCE_LINE_HEIGHT))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgb(if self.source.is_empty() {
                                p.faint
                            } else {
                                p.ink_soft
                            }))
                            .when(!self.source_expanded, |d| {
                                d.max_h(animated_max_h).overflow_hidden()
                            })
                            .when(self.source_expanded, |d| {
                                d.max_h(animated_max_h)
                                    .overflow_y_scroll()
                                    .track_scroll(&self.source_scroll)
                            })
                            .when(self.source.is_empty(), |d| {
                                d.cursor_pointer().on_click(
                                    cx.listener(|this, _, window, cx| this.edit_source(window, cx)),
                                )
                            })
                            .child(if self.source.is_empty() {
                                "点击编辑或按 E 输入原文…".to_owned()
                            } else {
                                self.source.clone()
                            }),
                    )
                    .when(self.source_overflow && !self.source_expanded, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .h(px(24.))
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(rgba(p.source_bg << 8), 0.),
                                    linear_color_stop(rgb(p.source_bg), 1.),
                                )),
                        )
                    }),
            )
    }

    fn source_edit_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let draft_chars = self.source_editor.read(cx).value().chars().count();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(p.surface))
            .with_animation(
                ("source-edit-enter", self.view_epoch),
                Animation::new(Duration::from_millis(140)).with_easing(ease_out_cubic),
                |el, delta| el.opacity(0.45 + 0.55 * delta),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(28.))
                            .h(px(28.))
                            .rounded(px(8.))
                            .bg(rgb(p.accent_soft))
                            .child(
                                Icon::new(IconName::Pencil)
                                    .size(px(14.))
                                    .text_color(rgb(p.accent)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(p.ink))
                            .child("编辑原文"),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded_full()
                            .bg(rgb(p.canvas))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink_soft))
                            .child(format!("{draft_chars} 字")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(shortcut_item(p, "Ctrl+Enter", "应用"))
                            .child(shortcut_item(p, "Esc", "取消")),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .p(px(10.))
                    .rounded(px(12.))
                    .bg(rgb(p.surface))
                    .border_1()
                    .border_color(rgb(p.accent_line))
                    .shadow(card_shadow(p, true))
                    .child(
                        Textarea::new(&self.source_editor)
                            .appearance(false)
                            .text_size(px(BODY_FONT_SIZE))
                            .line_height(px(BODY_LINE_HEIGHT))
                            .font_weight(FontWeight::NORMAL),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cancel-edit")
                            .label("取消")
                            .small()
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.editing_source = false;
                                this.focus.focus(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        primary_pill_btn(
                            p,
                            "apply-source",
                            IconName::Sparkles,
                            "应用并重新生成",
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.apply_source(window, cx))),
                    ),
            )
    }

    fn result_view(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = self.palette();
        let i = index(self.tab);
        let p = &self.pages[i];
        let has_content = !p.state.result.is_empty()
            || !p.state.reasoning.is_empty()
            || p.state.loading
            || p.state.error.is_some();
        let result_copied = self.is_copied("result");
        let section_title = if i == 0 { "译文" } else { "解释" };
        let speed = p.state.speed_label();
        let narrow = window.viewport_size().width < px(500.);
        let waiting_first = p.state.loading && p.state.result.is_empty();
        let status_text = if p.state.result.is_empty() {
            if self.thinking {
                "正在深度思考…"
            } else if i == 0 {
                "正在翻译…"
            } else {
                "正在解释…"
            }
        } else {
            "生成中…"
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(pal.surface))
            // Pinned result header strip — stays accessible while scrolling long output
            .when(has_content, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px_5()
                        .pt(px(12.))
                        .pb(px(6.))
                        .flex_shrink_0()
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(pal.muted))
                                .child(section_title),
                        )
                        .when(p.state.cached && !p.state.loading, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .bg(rgb(SUCCESS_SOFT))
                                    .border_1()
                                    .border_color(rgb(SUCCESS_LINE))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(SUCCESS))
                                    .child(
                                        Icon::new(IconName::Check)
                                            .size(px(13.))
                                            .text_color(rgb(SUCCESS)),
                                    )
                                    .child("本地缓存"),
                            )
                        })
                        .when(
                            !p.state.cached && !p.state.loading && !speed.is_empty() && !narrow,
                            |d| {
                                d.child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(pal.faint))
                                        .whitespace_nowrap()
                                        .child(speed),
                                )
                            },
                        )
                        .when(p.state.loading, |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(9.))
                                    .py(px(3.))
                                    .rounded_full()
                                    .bg(rgb(pal.accent_soft))
                                    .border_1()
                                    .border_color(rgb(pal.accent_line))
                                    .child(live_dot(
                                        pal.accent,
                                        if waiting_first {
                                            pulse_opacity(self.pulse_phase)
                                        } else {
                                            1.0
                                        },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(pal.accent))
                                            .child(status_text),
                                    ),
                            )
                        })
                        .child(div().flex_1())
                        .when(!p.state.result.is_empty(), |d| {
                            d.child(
                                quiet_action_pill(
                                    pal,
                                    "copy-result",
                                    if result_copied {
                                        IconName::Check
                                    } else {
                                        IconName::Copy
                                    },
                                    Some(if result_copied { "已复制" } else { "复制" }),
                                    !result_copied,
                                    result_copied,
                                    false,
                                )
                                .tooltip(tooltip_with_key("复制结果", Some("y")))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.copy(this.pages[i].state.result.clone(), "result", cx)
                                }))
                                .test_support(),
                            )
                        }),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id(("result-scroll", i))
                            .test_support()
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&p.scroll)
                            .px_5()
                            .when(has_content, |d| d.pt(px(6.)).pb_5())
                            .when(!has_content, |d| d.py_4())
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .with_animation(
                                        ("page-enter", self.tab_epoch),
                                        Animation::new(Duration::from_millis(120))
                                            .with_easing(ease_out_cubic),
                                        |el, delta| el.opacity(0.45 + 0.55 * delta),
                                    )
                                    // Collapsible thinking process
                                    .when(!p.state.reasoning.is_empty(), |d| {
                                        d.child(self.thinking_panel(
                                            "result-reasoning",
                                            i,
                                            &p.reason,
                                            p.reason_expanded,
                                            p.state.loading && p.state.result.is_empty(),
                                            p.state.reasoning.chars().count(),
                                            move |this, _, _, cx| {
                                                this.pages[i].reason_expanded =
                                                    !this.pages[i].reason_expanded;
                                                cx.notify();
                                            },
                                            window,
                                            cx,
                                        ))
                                    })
                                    // Lightweight stepped skeleton before first content token
                                    .when(
                                        p.state.loading
                                            && p.state.result.is_empty()
                                            && p.state.reasoning.is_empty(),
                                        |d| d.child(skeleton_lines(pal, self.pulse_phase)),
                                    )
                                    // Hero output
                                    .when(!p.state.result.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(rgb(pal.ink))
                                                .when(i == 0, |d| {
                                                    d.text_size(px(TRANSLATION_FONT_SIZE))
                                                        .line_height(px(TRANSLATION_LINE_HEIGHT))
                                                        .child(gpui_kit::base::SelectableText::new(
                                                            "translation-text",
                                                            p.state.result.clone(),
                                                        ))
                                                })
                                                .when(i != 0, |d| {
                                                    d.text_size(px(BODY_FONT_SIZE))
                                                        .line_height(px(BODY_LINE_HEIGHT))
                                                        .child(
                                                            TextView::new(&p.body)
                                                                .selectable(true)
                                                                .style(markdown_style(pal))
                                                                .w_full(),
                                                        )
                                                }),
                                        )
                                    })
                                    // Tasteful empty state
                                    .when(!has_content, |d| {
                                        d.child(
                                            div()
                                                .py_12()
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .gap_3()
                                                .child(
                                                    div()
                                                        .w(px(48.))
                                                        .h(px(48.))
                                                        .rounded(px(13.))
                                                        .bg(rgb(pal.accent_soft))
                                                        .border_1()
                                                        .border_color(rgb(pal.accent_line))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            Icon::new(tab_icon(self.tab))
                                                                .size(px(22.))
                                                                .text_color(rgb(pal.accent)),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(18.))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgb(pal.ink))
                                                        .child(if i == 0 {
                                                            "随时开始翻译"
                                                        } else {
                                                            "随时深度解读"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(14.5))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(rgb(pal.muted))
                                                        .child(
                                                            "划词即可触发，或点击下方输入一段文本",
                                                        ),
                                                )
                                                .child(
                                                    quiet_action_pill(
                                                        pal,
                                                        "empty-edit-source",
                                                        IconName::Pencil,
                                                        Some("输入原文"),
                                                        true,
                                                        false,
                                                        false,
                                                    )
                                                    .mt_1()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.edit_source(window, cx)
                                                    })),
                                                ),
                                        )
                                    })
                                    // Harmonized error banner with retry
                                    .when_some(p.state.error.clone(), |d, e| {
                                        d.child(
                                            div()
                                                .p_3()
                                                .rounded(px(10.))
                                                .bg(rgb(DANGER_SOFT))
                                                .border_1()
                                                .border_color(rgb(DANGER_LINE))
                                                .flex()
                                                .items_start()
                                                .gap(px(10.))
                                                .child(
                                                    Icon::new(IconName::CircleAlert)
                                                        .size(px(16.))
                                                        .mt(px(2.))
                                                        .text_color(rgb(DANGER)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(13.5))
                                                        .line_height(px(20.))
                                                        .text_color(rgb(DANGER))
                                                        .child(e),
                                                )
                                                .child(
                                                    quiet_action_pill(
                                                        pal,
                                                        "error-retry",
                                                        IconName::RotateCw,
                                                        Some("重试"),
                                                        false,
                                                        false,
                                                        false,
                                                    )
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.commit_model(window, cx);
                                                        this.start_current(true, cx);
                                                    })),
                                                ),
                                        )
                                    }),
                            ),
                    )
                    .vertical_scrollbar(&p.scroll),
            )
    }

    fn attachment(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = self.palette();
        let path = self.screenshot.as_ref().map(|s| s.path.clone());
        let preview_open = self.preview && path.is_some();
        let preview_presence = Presence::new("vision-preview-presence", preview_open)
            .transition(Transition::new(Duration::from_millis(220)).easing(Easing::EaseOut))
            .sample(window, cx);
        let vh = window.viewport_size().height.as_f32();
        let max_preview_h = px(((vh - 230.) * 0.6).clamp(36., 220.));

        div()
            .flex()
            .flex_col()
            .px_4()
            .py(px(9.))
            .gap(px(8.))
            .bg(rgb(pal.source_bg))
            .border_b_1()
            .border_color(rgb(pal.line))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .when_some(path.clone(), |d, p| {
                        d.child(
                            div()
                                .id("attachment-preview")
                                .test_support()
                                .p(px(2.))
                                .rounded(px(8.))
                                .bg(rgb(pal.surface))
                                .border_1()
                                .border_color(if self.preview {
                                    rgb(pal.accent_line)
                                } else {
                                    rgb(pal.line)
                                })
                                .cursor_pointer()
                                .hover(move |s| s.border_color(rgb(pal.accent_ring)))
                                .tooltip(tooltip_with_key(
                                    if self.preview {
                                        "收起大图预览"
                                    } else {
                                        "展开大图预览"
                                    },
                                    None,
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.preview = !this.preview;
                                    cx.notify();
                                }))
                                .child(
                                    screenshot_preview::show(p)
                                        .w(px(46.))
                                        .h(px(32.))
                                        .rounded(px(5.))
                                        .object_fit(ObjectFit::Contain),
                                ),
                        )
                    })
                    .when(path.is_none(), |d| {
                        d.child(
                            div()
                                .w(px(32.))
                                .h(px(32.))
                                .rounded(px(8.))
                                .bg(rgb(pal.accent_soft))
                                .border_1()
                                .border_color(rgb(pal.accent_line))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .child(
                                    Icon::new(IconName::Image)
                                        .size(px(15.))
                                        .text_color(rgb(pal.accent)),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(pal.ink))
                                    .child(if path.is_some() {
                                        "已附加截图"
                                    } else {
                                        "截取屏幕区域"
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(pal.muted))
                                    .child(if path.is_some() {
                                        if self.preview {
                                            "点击缩略图收起预览"
                                        } else {
                                            "点击缩略图展开预览"
                                        }
                                    } else {
                                        "识别文字、代码、报错或图表"
                                    }),
                            ),
                    )
                    .child(
                        quiet_action_pill(
                            pal,
                            "capture",
                            IconName::Camera,
                            Some(if self.capturing {
                                "截图中…"
                            } else if path.is_some() {
                                "重截"
                            } else {
                                "截图分析"
                            }),
                            path.is_none(),
                            false,
                            self.capturing,
                        )
                        .when(!self.capturing, |d| {
                            d.on_click(cx.listener(|this, _, window, cx| this.capture(window, cx)))
                        }),
                    )
                    .when(path.is_some(), |d| {
                        d.child(
                            quiet_action_pill(
                                pal,
                                "remove-attachment",
                                IconName::X,
                                None,
                                false,
                                false,
                                false,
                            )
                            .tooltip(tooltip_with_key("移除截图", None))
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.pages[3].clear(cx);
                                    this.set_screenshot(None, window, cx);
                                    this.preview = false;
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
            .when(preview_presence.should_render(), |d| {
                d.when_some(path, |d, p| {
                    let progress = preview_presence.progress.clamp(0., 1.);
                    let body = div()
                        .w_full()
                        .p(px(4.))
                        .rounded(px(10.))
                        .bg(rgb(pal.surface))
                        .border_1()
                        .border_color(rgb(pal.line))
                        .opacity(progress)
                        .child(
                            screenshot_preview::show(p)
                                .w_full()
                                .max_h(max_preview_h)
                                .rounded(px(7.))
                                .object_fit(ObjectFit::Contain),
                        )
                        .into_any_element();
                    d.child(MotionReveal::new("vision-preview-reveal", progress, body))
                })
            })
    }

    fn conversation(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = self.palette();
        let i = index(self.tab);
        let p = &self.pages[i];
        let loading = p.state.loading;
        let last_ix = p.state.entries.len().saturating_sub(1);
        let waiting_first = loading
            && p.state
                .entries
                .last()
                .is_none_or(|e| e.role != "assistant" || e.content.is_empty());

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(rgb(pal.surface))
            .child(
                div()
                    .id(("chat-scroll", i))
                    .test_support()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&p.scroll)
                    .px_5()
                    .py_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_4()
                            .w_full()
                            .min_w_0()
                            .when_some(p.pending_reply_scroll, |d, n| {
                                let weak = cx.entity().downgrade();
                                let id = p.state.request_id;
                                d.on_children_prepainted(move |bounds, _, cx| {
                                    let Some(reply) = bounds.get(n) else {
                                        return;
                                    };
                                    let _ = weak.update(cx, |this, cx| {
                                        let page = &mut this.pages[i];
                                        if page.state.request_id != id
                                            || page.pending_reply_scroll != Some(n)
                                        {
                                            return;
                                        }
                                        page.pending_reply_scroll = None;
                                        let mut offset = page.scroll.offset();
                                        offset.y = (offset.y + page.scroll.bounds().top()
                                            - reply.top())
                                            .clamp(-page.scroll.max_offset().y, px(0.));
                                        page.scroll.set_offset(offset);
                                        cx.notify();
                                    });
                                })
                            })
                            .with_animation(
                                ("chat-page-enter", self.tab_epoch),
                                Animation::new(Duration::from_millis(120))
                                    .with_easing(ease_out_cubic),
                                |el, delta| el.opacity(0.45 + 0.55 * delta),
                            )
                            // Empty state
                            .when(p.state.entries.is_empty(), |d| {
                                let has_source_ctx = i == 2
                                    && p.state.include_context
                                    && !self.source.trim().is_empty();
                                d.child(
                                    div()
                                        .py_10()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(10.))
                                        .child(
                                            div()
                                                .w(px(48.))
                                                .h(px(48.))
                                                .rounded(px(13.))
                                                .bg(rgb(pal.accent_soft))
                                                .border_1()
                                                .border_color(rgb(pal.accent_line))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    Icon::new(tab_icon(self.tab))
                                                        .size(px(22.))
                                                        .text_color(rgb(pal.accent)),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(18.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(pal.ink))
                                                .child(if i == 3 {
                                                    "视觉分析与追问"
                                                } else {
                                                    "开始一段对话"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(pal.muted))
                                                .child(if i == 3 {
                                                    "截图发给视觉模型，分析文字、报错、代码或图表"
                                                } else {
                                                    "围绕选中的内容继续追问，或自由探讨任何问题"
                                                }),
                                        )
                                        .when(has_source_ctx, |d| {
                                            d.child(
                                                div()
                                                    .mt_1()
                                                    .px(px(12.))
                                                    .py(px(5.))
                                                    .rounded_full()
                                                    .bg(rgb(pal.accent_soft))
                                                    .border_1()
                                                    .border_color(rgb(pal.accent_line))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .text_size(px(13.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(pal.accent))
                                                    .child(
                                                        Icon::new(IconName::Link2)
                                                            .size(px(14.))
                                                            .text_color(rgb(pal.accent)),
                                                    )
                                                    .child("已自动关联当前原文上下文"),
                                            )
                                        }),
                                )
                            })
                            // Transcript entries
                            .children(p.state.entries.iter().zip(&p.rows).enumerate().map(
                                |(n, (entry, row))| {
                                    let user = entry.role == "user";
                                    let editing = self.editing_message == Some((self.tab, n));
                                    let msg_tag = format!("msg-{i}-{n}");
                                    let copied = self.is_copied(&msg_tag);
                                    let is_streaming_here = loading && !user && n == last_ix;

                                    div()
                                        .id(("message", n))
                                        .test_support()
                                        .w_full()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.))
                                        .when(user && !editing, |d| d.items_end())
                                        .with_animation(
                                            ("msg-enter", i * 1000 + n),
                                            Animation::new(Duration::from_millis(140))
                                                .with_easing(ease_out_cubic),
                                            |el, delta| el.opacity(0.45 + 0.55 * delta),
                                        )
                                        // Assistant subtle role header
                                        .when(!user, |d| {
                                            d.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .child(
                                                        div()
                                                            .w(px(22.))
                                                            .h(px(22.))
                                                            .rounded(px(6.))
                                                            .bg(rgb(pal.accent_soft))
                                                            .border_1()
                                                            .border_color(rgb(pal.accent_line))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                Icon::new(IconName::Sparkles)
                                                                    .size(px(13.))
                                                                    .text_color(rgb(pal.accent)),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(13.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(pal.muted))
                                                            .child("Pop Translate"),
                                                    )
                                                    .when(is_streaming_here, |d| {
                                                        d.child(live_dot(
                                                            pal.accent,
                                                            if waiting_first {
                                                                pulse_opacity(self.pulse_phase)
                                                            } else {
                                                                1.0
                                                            },
                                                        ))
                                                    }),
                                            )
                                        })
                                        // Inline editing state
                                        .when(editing, |d| {
                                            d.child(
                                                div()
                                                    .w_full()
                                                    .p(px(10.))
                                                    .rounded(px(12.))
                                                    .bg(rgb(pal.surface))
                                                    .border_1()
                                                    .border_color(rgb(pal.accent_line))
                                                    .shadow(card_shadow(pal, true))
                                                    .flex()
                                                    .flex_col()
                                                    .gap_2()
                                                    .child(
                                                        Textarea::new(&self.message_editor)
                                                            .appearance(false),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(shortcut_item(
                                                                pal,
                                                                "Ctrl+Enter",
                                                                "保存",
                                                            ))
                                                            .child(div().flex_1())
                                                            .child(
                                                                Button::new("message-edit-cancel")
                                                                    .label("取消")
                                                                    .small()
                                                                    .ghost()
                                                                    .on_click(cx.listener(
                                                                        |this, _, _, cx| {
                                                                            this.editing_message =
                                                                                None;
                                                                            cx.notify();
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                primary_pill_btn(
                                                                    pal,
                                                                    "message-edit-save",
                                                                    IconName::SendHorizontal,
                                                                    "保存并重发",
                                                                    false,
                                                                )
                                                                .on_click(cx.listener(
                                                                    |this, _, window, cx| {
                                                                        this.apply_message(
                                                                            window, cx,
                                                                        )
                                                                    },
                                                                )),
                                                            ),
                                                    ),
                                            )
                                        })
                                        // Normal message presentation
                                        .when(!editing, |d| {
                                            d.when(!entry.reasoning.is_empty(), |d| {
                                                d.child(self.thinking_panel(
                                                    "reasoning",
                                                    n,
                                                    &row.reason,
                                                    entry.expanded,
                                                    is_streaming_here && entry.content.is_empty(),
                                                    entry.reasoning.chars().count(),
                                                    move |this, _, _, cx| {
                                                        let e = &mut this.pages[i].state.entries[n];
                                                        e.expanded = !e.expanded;
                                                        cx.notify();
                                                    },
                                                    window,
                                                    cx,
                                                ))
                                            })
                                            .when(
                                                is_streaming_here
                                                    && entry.content.is_empty()
                                                    && entry.reasoning.is_empty(),
                                                |d| d.child(skeleton_lines(pal, self.pulse_phase)),
                                            )
                                            .when(!entry.content.is_empty(), |d| {
                                                d.child(
                                                    div()
                                                        .min_w_0()
                                                        .when(user, |d| {
                                                            d.max_w(relative(0.85))
                                                                .px(px(14.))
                                                                .py(px(10.))
                                                                .rounded(px(14.))
                                                                .rounded_tr(px(4.))
                                                                .bg(rgb(pal.accent_soft))
                                                                .border_1()
                                                                .border_color(rgb(pal.accent_line))
                                                                .text_size(px(14.))
                                                                .line_height(px(26.))
                                                                .font_weight(FontWeight::NORMAL)
                                                                .text_color(rgb(pal.ink))
                                                                .child(
                                                                    gpui_kit::base::SelectableText::new(
                                                                        ("user-text", n),
                                                                        entry.content.clone(),
                                                                    ),
                                                                )
                                                        })
                                                        .when(!user, |d| {
                                                            d.w_full()
                                                                .text_size(px(BODY_FONT_SIZE))
                                                                .line_height(px(BODY_LINE_HEIGHT))
                                                                .font_weight(FontWeight::NORMAL)
                                                                .text_color(rgb(pal.ink))
                                                                .child(
                                                                    TextView::new(&row.body)
                                                                        .selectable(true)
                                                                        .style(markdown_style(pal))
                                                                        .w_full(),
                                                                )
                                                        }),
                                                )
                                            })
                                            // Quiet micro-actions
                                            .when(!entry.content.is_empty(), |d| {
                                                let tag_for_click = msg_tag.clone();
                                                d.child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(2.))
                                                        .child(
                                                            quiet_action_pill(
                                                                pal,
                                                                ("copy-message", n),
                                                                if copied {
                                                                    IconName::Check
                                                                } else {
                                                                    IconName::Copy
                                                                },
                                                                if copied {
                                                                    Some("已复制")
                                                                } else {
                                                                    None
                                                                },
                                                                false,
                                                                copied,
                                                                false,
                                                            )
                                                            .tooltip(tooltip_with_key("复制", None))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.copy(
                                                                        this.pages[i].state.entries
                                                                            [n]
                                                                            .content
                                                                            .clone(),
                                                                        tag_for_click.clone(),
                                                                        cx,
                                                                    )
                                                                },
                                                            )),
                                                        )
                                                        .when(user, |d| {
                                                            d.child(
                                                                quiet_action_pill(
                                                                    pal,
                                                                    ("edit-message", n),
                                                                    IconName::Pencil,
                                                                    None,
                                                                    false,
                                                                    false,
                                                                    loading,
                                                                )
                                                                .tooltip(tooltip_with_key(
                                                                    "编辑并重发",
                                                                    None,
                                                                ))
                                                                .when(!loading, |d| {
                                                                    d.on_click(cx.listener(
                                                                        move |this, _, window, cx| {
                                                                            this.edit_message(
                                                                                n, window, cx,
                                                                            )
                                                                        },
                                                                    ))
                                                                }),
                                                            )
                                                        })
                                                        .when(!user, |d| {
                                                            d.child(
                                                                quiet_action_pill(
                                                                    pal,
                                                                    ("regenerate-message", n),
                                                                    IconName::RotateCw,
                                                                    None,
                                                                    false,
                                                                    false,
                                                                    loading,
                                                                )
                                                                .tooltip(tooltip_with_key(
                                                                    "重新生成",
                                                                    None,
                                                                ))
                                                                .when(!loading, |d| {
                                                                    d.on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            if let Some(u) = this
                                                                                .pages[i]
                                                                                .state
                                                                                .entries[..n]
                                                                                .iter()
                                                                                .rposition(|e| {
                                                                                    e.role == "user"
                                                                                })
                                                                            {
                                                                                if let Some((
                                                                                    history,
                                                                                    input,
                                                                                )) = this.pages[i]
                                                                                    .state
                                                                                    .replay_request(
                                                                                        u, None,
                                                                                    )
                                                                                {
                                                                                    let mut r =
                                                                                        this.request(
                                                                                            TABS[i],
                                                                                        );
                                                                                    r.history =
                                                                                        history;
                                                                                    r.input = input;
                                                                                    this.submit_request(
                                                                                        r, RequestAction::Replay(u), None, cx,
                                                                                    );
                                                                                }
                                                                            } else if i == 3 {
                                                                                this.analyze_vision(
                                                                                    cx,
                                                                                );
                                                                            }
                                                                        },
                                                                    ))
                                                                }),
                                                            )
                                                        }),
                                                )
                                            })
                                        })
                                },
                            ))
                            // Active streaming whisper at bottom of transcript
                            .when(loading, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(live_dot(
                                            pal.accent,
                                            if waiting_first {
                                                pulse_opacity(self.pulse_phase)
                                            } else {
                                                1.0
                                            },
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(pal.accent))
                                                .child(if self.thinking && i != 3 {
                                                    "正在思考并回复…"
                                                } else {
                                                    "正在生成回复…"
                                                }),
                                        ),
                                )
                            })
                            // Error card
                            .when_some(p.state.error.clone(), |d, e| {
                                d.child(
                                    div()
                                        .p_3()
                                        .rounded(px(10.))
                                        .bg(rgb(DANGER_SOFT))
                                        .border_1()
                                        .border_color(rgb(DANGER_LINE))
                                        .flex()
                                        .items_start()
                                        .gap(px(10.))
                                        .child(
                                            Icon::new(IconName::CircleAlert)
                                                .size(px(16.))
                                                .mt(px(2.))
                                                .text_color(rgb(DANGER)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(13.5))
                                                .text_color(rgb(DANGER))
                                                .child(e),
                                        ),
                                )
                            }),
                    ),
            )
            .vertical_scrollbar(&p.scroll)
    }

    fn model_pill(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let i = index(self.tab);
        let narrow = window.viewport_size().width < px(500.);
        let focused = self
            .model_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let input_w = if narrow { px(96.) } else { px(140.) };

        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(30.))
            .pl(px(8.))
            .pr(px(4.))
            .rounded(px(8.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(if focused { p.accent_ring } else { p.line }))
            .when(focused, |d| d.shadow(card_shadow(p, true)))
            .child(
                Icon::new(IconName::Cpu)
                    .size(px(14.5))
                    .text_color(rgb(p.accent)),
            )
            .child(
                div()
                    .w(input_w)
                    .min_w(px(76.))
                    .flex()
                    .items_center()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(Input::new(&self.model_input).appearance(false).small()),
            )
            .child(
                div()
                    .id("model-preset")
                    .test_support()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(22.))
                    .h(px(22.))
                    .rounded(px(6.))
                    .text_color(rgb(p.ink_soft))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(p.canvas)).text_color(rgb(p.accent)))
                    .tooltip(tooltip_with_key("切换预设模型", None))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let m = if this.pages[i].state.model == crate::config::DEFAULT_MODEL {
                            "deepseek-v4-pro"
                        } else {
                            crate::config::DEFAULT_MODEL
                        };
                        this.pages[i].cancel();
                        this.pages[i].state.model = m.into();
                        this.model_input
                            .update(cx, |s, cx| s.set_value(m, window, cx));
                        if i < 2 {
                            this.start_current(true, cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::new(IconName::ArrowLeftRight)
                            .size(px(13.))
                            .text_color(rgb(p.ink_soft)),
                    ),
            )
    }

    fn mode_segmented(
        &self,
        vision: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        let slot = usize::from(vision);
        let detailed = if vision {
            self.vision_detailed
        } else {
            self.detailed
        };
        let active_ix = usize::from(detailed);
        let pill = self.mode_rects[slot].map(|rects| {
            let (target_left, target_width) = rects[active_ix];
            (
                spring(
                    ElementId::from(("mode-pill-left", slot)),
                    target_left,
                    spring_pill(),
                    window,
                    cx,
                ),
                spring(
                    ElementId::from(("mode-pill-width", slot)),
                    target_width,
                    spring_pill(),
                    window,
                    cx,
                ),
            )
        });
        let has_rects = pill.is_some();
        let weak = cx.entity().downgrade();
        let labels = if vision {
            ["智能", "详细"]
        } else {
            ["简短", "详细"]
        };
        let ids = ["mode-short", "mode-detailed"];

        div()
            .p(px(2.))
            .rounded(px(8.))
            .bg(rgb(p.canvas))
            .border_1()
            .border_color(rgb(p.line))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .when_some(pill, |d, (pill_left, pill_width)| {
                        d.when(pill_width > px(0.), |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(pill_left)
                                    .w(pill_width)
                                    .rounded(px(6.))
                                    .bg(rgb(p.surface))
                                    .border_1()
                                    .border_color(rgb(p.accent_line)),
                            )
                        })
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(1.))
                            .on_children_prepainted(move |bounds, _, cx| {
                                if bounds.len() == 2 {
                                    let origin = bounds[0].origin.x;
                                    let measured = [
                                        (bounds[0].origin.x - origin, bounds[0].size.width),
                                        (bounds[1].origin.x - origin, bounds[1].size.width),
                                    ];
                                    let _ = weak.update(cx, |this, cx| {
                                        let changed = match this.mode_rects[slot] {
                                            None => true,
                                            Some(prev) => prev.iter().zip(measured.iter()).any(
                                                |((pl, pw), (ml, mw))| {
                                                    (*pl - *ml).abs() > px(0.5)
                                                        || (*pw - *mw).abs() > px(0.5)
                                                },
                                            ),
                                        };
                                        if changed {
                                            this.mode_rects[slot] = Some(measured);
                                            cx.notify();
                                        }
                                    });
                                }
                            })
                            .children([0usize, 1usize].into_iter().map(|idx| {
                                let selected = active_ix == idx;
                                let next_detailed = idx == 1;
                                div()
                                    .id(ids[idx])
                                    .test_support()
                                    .h(px(26.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .when(selected && !has_rects, |d| {
                                        d.bg(rgb(p.surface))
                                            .border_1()
                                            .border_color(rgb(p.accent_line))
                                    })
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(if selected { p.accent } else { p.ink_soft }))
                                    .cursor_pointer()
                                    .when(!selected, |d| d.hover(move |s| s.text_color(rgb(p.ink))))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if vision {
                                            this.vision_detailed = next_detailed;
                                        } else {
                                            this.detailed = next_detailed;
                                        }
                                        this.commit_model(window, cx);
                                        if vision {
                                            this.analyze_vision(cx);
                                        } else {
                                            this.start_current(true, cx);
                                        }
                                    }))
                                    .child(labels[idx])
                            })),
                    ),
            )
    }

    fn footer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let i = index(self.tab);
        let loading = self.pages[i].state.loading;
        let speed = self.pages[i].state.speed_label();
        let narrow = window.viewport_size().width < px(500.);

        if i < 2 {
            // Translate & Explain: single sleek, unified footer bar
            div()
                .id("footer")
                .test_support()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_x(px(8.))
                .gap_y(px(6.))
                .px_4()
                .py(px(10.))
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.chrome))
                .child(self.model_pill(window, cx))
                .child(
                    quiet_action_pill(
                        p,
                        "thinking",
                        IconName::Brain,
                        Some("思考"),
                        self.thinking,
                        false,
                        false,
                    )
                    .tooltip(tooltip_with_key("深度思考", Some("t")))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_thinking(cx))),
                )
                .when(i == 1, |d| d.child(self.mode_segmented(false, window, cx)))
                .child(div().flex_1().min_w(px(6.)))
                .when(loading, |d| {
                    d.child(
                        primary_pill_btn(p, "stop", IconName::Square, "停止", true)
                            .tooltip(tooltip_with_key("停止生成", Some("escape")))
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                            .test_support(),
                    )
                })
                .when(!loading, |d| {
                    d.child(
                        primary_pill_btn(
                            p,
                            "primary-action",
                            IconName::RotateCw,
                            if narrow { "重试" } else { "重新生成" },
                            false,
                        )
                        .tooltip(tooltip_with_key("重新生成", Some("r")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.commit_model(window, cx);
                            this.start_current(true, cx);
                        }))
                        .test_support(),
                    )
                })
        } else {
            // Chat & Vision: elevated composer card + quiet meta strip
            let composer_focused = self.composer.read(cx).focus_handle(cx).is_focused(window);
            let include_ctx = self.pages[i].state.include_context;

            div()
                .id("footer")
                .test_support()
                .flex()
                .flex_col()
                .gap(px(7.))
                .px_3()
                .py(px(8.))
                .flex_shrink_0()
                .border_t_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.chrome))
                // Integrated composer card
                .child(
                    div()
                        .w_full()
                        .rounded(px(12.))
                        .bg(rgb(p.surface))
                        .border_1()
                        .border_color(rgb(if composer_focused {
                            p.accent_ring
                        } else {
                            p.line
                        }))
                        .shadow(card_shadow(p, composer_focused))
                        .flex()
                        .flex_col()
                        .child(
                            div().px(px(8.)).pt(px(5.)).pb(px(2.)).child(
                                Textarea::new(&self.composer)
                                    .appearance(false)
                                    .text_size(px(14.))
                                    .line_height(px(26.))
                                    .font_weight(FontWeight::NORMAL),
                            ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .px(px(7.))
                                .pb(px(6.))
                                .pt(px(2.))
                                .child(
                                    quiet_action_pill(
                                        p,
                                        "context",
                                        IconName::Link2,
                                        if narrow { None } else { Some("上下文") },
                                        include_ctx,
                                        false,
                                        false,
                                    )
                                    .tooltip(tooltip_with_key(
                                        if include_ctx {
                                            "上下文：开（点击关闭）"
                                        } else {
                                            "上下文：关（点击开启）"
                                        },
                                        Some("x"),
                                    ))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.pages[i].state.include_context =
                                                !this.pages[i].state.include_context;
                                            this.touch();
                                            cx.notify();
                                        },
                                    )),
                                )
                                .when(i == 2, |d| {
                                    d.child(
                                        quiet_action_pill(
                                            p,
                                            "thinking",
                                            IconName::Brain,
                                            if narrow { None } else { Some("思考") },
                                            self.thinking,
                                            false,
                                            false,
                                        )
                                        .tooltip(tooltip_with_key("深度思考", Some("t")))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.toggle_thinking(cx)),
                                        ),
                                    )
                                })
                                .when(i == 3, |d| d.child(self.mode_segmented(true, window, cx)))
                                .child(
                                    quiet_action_pill(
                                        p,
                                        "clear-chat",
                                        IconName::Eraser,
                                        None,
                                        false,
                                        false,
                                        false,
                                    )
                                    .tooltip(tooltip_with_key("清空全部对话与上下文", None))
                                    .on_click(cx.listener(|this, _, _, cx| this.clear_context(cx)))
                                    .test_support(),
                                )
                                .child(div().flex_1().min_w(px(4.)))
                                .when(loading, |d| {
                                    d.child(
                                        primary_pill_btn(p, "stop", IconName::Square, "停止", true)
                                            .tooltip(tooltip_with_key("停止生成", Some("escape")))
                                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
                                            .test_support(),
                                    )
                                })
                                .when(!loading, |d| {
                                    d.child(
                                        primary_pill_btn(
                                            p,
                                            "primary-action",
                                            IconName::SendHorizontal,
                                            "发送",
                                            false,
                                        )
                                        .tooltip(tooltip_with_key("发送消息", Some("enter")))
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.send(window, cx)
                                            }),
                                        )
                                        .test_support(),
                                    )
                                }),
                        ),
                )
                // Slim meta row: inline model pill + telemetry
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(2.))
                        .child(self.model_pill(window, cx))
                        .child(div().flex_1())
                        .when(!speed.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(p.muted))
                                    .whitespace_nowrap()
                                    .child(speed),
                            )
                        }),
                )
        }
    }

    fn settings_input(
        &self,
        state: &Entity<InputState>,
        window: &Window,
        cx: &App,
    ) -> impl IntoElement {
        let p = self.palette();
        let focused = state.read(cx).focus_handle(cx).is_focused(window);
        div()
            .w_full()
            .h(px(38.))
            .px(px(11.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(if focused { p.accent_ring } else { p.line }))
            .when(focused, |d| d.shadow(card_shadow(p, true)))
            .text_size(px(14.))
            .font_weight(FontWeight::NORMAL)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .child(Input::new(state).appearance(false)),
            )
    }

    fn history_view(&self, panel: &HistoryPanel, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let entries = panel.entries.as_ref().and_then(|r| r.as_ref().ok());
        let selected = panel
            .selected
            .and_then(|i| entries.and_then(|rows| rows.get(i)));
        let status = match &panel.entries {
            None => Some("正在读取历史记录…"),
            Some(Err(_)) => Some("无法读取历史记录"),
            Some(Ok(rows)) if rows.is_empty() => Some("暂无历史记录"),
            _ => None,
        };
        div()
            .id("history-view")
            .test_support()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_2()
                    .h(px(48.))
                    .px_4()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        header_icon_btn(p, "history-back", IconName::ArrowLeft, false, false)
                            .tooltip(tooltip_with_key(
                                if selected.is_some() {
                                    "返回历史记录"
                                } else {
                                    "关闭历史记录"
                                },
                                Some("escape"),
                            ))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.history_back(window, cx);
                            }))
                            .test_support(),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if selected.is_some() {
                                "记录详情"
                            } else {
                                "历史记录"
                            }),
                    )
                    .when_some(selected, |d, entry| {
                        d.child(
                            div()
                                .ml_auto()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(rgb(p.muted))
                                .child(if entry.model.is_empty() {
                                    entry.last_used.clone()
                                } else {
                                    format!("{} · {}", entry.last_used, entry.model)
                                }),
                        )
                    }),
            )
            .when_some(status, |d, message| {
                d.child(
                    div()
                        .id("history-status")
                        .test_support()
                        .flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(p.muted))
                        .child(message),
                )
            })
            .when_some(selected, |d, entry| {
                d.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .id("history-detail")
                                .test_support()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&panel.detail_scroll)
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_4()
                                .child(self.history_text(
                                    "原文",
                                    "history-source",
                                    &entry.source,
                                    cx,
                                ))
                                .child(self.history_text(
                                    "结果",
                                    "history-result",
                                    &entry.result,
                                    cx,
                                )),
                        )
                        .vertical_scrollbar(&panel.detail_scroll),
                )
            })
            .when(selected.is_none() && status.is_none(), |d| {
                let count = entries.map_or(0, Vec::len);
                d.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            uniform_list(
                                "history-list",
                                count,
                                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                    let Some(entries) = this
                                        .history_panel
                                        .as_ref()
                                        .and_then(|panel| panel.entries.as_ref())
                                        .and_then(|entries| entries.as_ref().ok())
                                    else {
                                        return Vec::new();
                                    };
                                    range
                                        .map(|i| this.history_row(i, &entries[i], cx))
                                        .collect()
                                }),
                            )
                            .size_full()
                            .track_scroll(&panel.list_scroll),
                        )
                        .vertical_scrollbar(&panel.list_scroll),
                )
            })
    }

    fn history_row(&self, i: usize, entry: &HistoryEntry, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let preview = |text: &str| {
            text.trim()
                .chars()
                .take(180)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
        };
        div()
            .id(("history-row", i))
            .test_support()
            .w_full()
            .h(px(68.))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(rgb(p.line_soft))
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(p.canvas)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(panel) = &mut this.history_panel {
                    panel.selected = Some(i);
                    panel.detail_scroll.set_offset(Point::default());
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(preview(&entry.source)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(rgb(p.ink_soft))
                            .child(preview(&entry.result)),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .text_color(rgb(p.muted))
                    .child(entry.last_used.clone()),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(px(14.))
                    .text_color(rgb(p.muted)),
            )
            .into_any_element()
    }

    fn history_text(
        &self,
        label: &'static str,
        tag: &'static str,
        text: &str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette();
        let text: SharedString = text.to_owned().into();
        let copied = self.is_copied(tag);
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label)
                    .child(
                        quiet_action_pill(
                            p,
                            tag,
                            if copied {
                                IconName::Check
                            } else {
                                IconName::Copy
                            },
                            None,
                            false,
                            copied,
                            false,
                        )
                        .tooltip(tooltip_with_key(
                            if tag == "history-source" {
                                "复制原文"
                            } else {
                                "复制结果"
                            },
                            None,
                        ))
                        .on_click(cx.listener({
                            let text = text.clone();
                            move |this, _, _, cx| this.copy(text.to_string(), tag, cx)
                        })),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .rounded(px(8.))
                    .bg(rgb(p.source_bg))
                    .px_3()
                    .py_2()
                    .line_height(px(22.))
                    .child(text),
            )
    }

    fn settings_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let narrow = window.viewport_size().width < px(500.);
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(p.surface))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("settings-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.settings_scroll)
                            .px_5()
                            .py_4()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(540.))
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .pb_2()
                                    .with_animation(
                                        ("settings-enter", self.view_epoch),
                                        Animation::new(Duration::from_millis(140))
                                            .with_easing(ease_out_cubic),
                                        |el, delta| el.opacity(0.45 + 0.55 * delta),
                                    )
                                    // Settings header
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_3()
                                            .child(
                                                div()
                                                    .w(px(38.))
                                                    .h(px(38.))
                                                    .rounded(px(10.))
                                                    .bg(rgb(p.accent_soft))
                                                    .border_1()
                                                    .border_color(rgb(p.accent_line))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .flex_shrink_0()
                                                    .child(
                                                        Icon::new(IconName::SlidersHorizontal)
                                                            .size(px(18.))
                                                            .text_color(rgb(p.accent)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.))
                                                    .child(
                                                        div()
                                                            .text_size(px(20.))
                                                            .line_height(px(26.))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(rgb(p.ink))
                                                            .child("连接你的 AI 模型"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(13.5))
                                                            .line_height(px(20.))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(p.muted))
                                                            .child(
                                                                "支持 OpenAI 兼容接口 · 配置存于本机 · 环境变量优先",
                                                            ),
                                                    ),
                                            ),
                                    )
                                    // Card 1: API connection
                                    .child(
                                        div()
                                            .p(px(14.))
                                            .rounded(px(12.))
                                            .bg(rgb(p.chrome))
                                            .border_1()
                                            .border_color(rgb(p.line))
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.))
                                                            .text_size(px(14.))
                                                            .line_height(px(20.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(p.ink_soft))
                                                            .child(
                                                                Icon::new(IconName::Key)
                                                                    .size(px(15.))
                                                                    .text_color(rgb(p.accent)),
                                                            )
                                                            .child("API Key"),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .child(self.settings_input(
                                                                        &self.key_input,
                                                                        window,
                                                                        cx,
                                                                    )),
                                                            )
                                                            .child(
                                                                quiet_action_pill(
                                                                    p,
                                                                    "reveal-key",
                                                                    if self.show_key {
                                                                        IconName::EyeOff
                                                                    } else {
                                                                        IconName::Eye
                                                                    },
                                                                    Some(if self.show_key {
                                                                        "隐藏"
                                                                    } else {
                                                                        "显示"
                                                                    }),
                                                                    false,
                                                                    false,
                                                                    false,
                                                                )
                                                                .h(px(38.))
                                                                .border_color(rgb(p.line))
                                                                .bg(rgb(p.surface))
                                                                .on_click(cx.listener(
                                                                    |this, _, window, cx| {
                                                                        this.show_key =
                                                                            !this.show_key;
                                                                        this.key_input.update(
                                                                            cx,
                                                                            |s, cx| {
                                                                                s.set_masked(
                                                                                    !this.show_key,
                                                                                    window,
                                                                                    cx,
                                                                                )
                                                                            },
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .test_support(),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.))
                                                            .text_size(px(14.))
                                                            .line_height(px(20.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(p.ink_soft))
                                                            .child(
                                                                Icon::new(IconName::Globe)
                                                                    .size(px(15.))
                                                                    .text_color(rgb(p.accent)),
                                                            )
                                                            .child("API 地址"),
                                                    )
                                                    .child(self.settings_input(
                                                        &self.url_input,
                                                        window,
                                                        cx,
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.))
                                                            .line_height(px(20.))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(rgb(p.muted))
                                                            .child(
                                                                "填写完整的 chat/completions 接口地址",
                                                            ),
                                                    ),
                                            ),
                                    )
                                    // Card 2: Models
                                    .child(
                                        div()
                                            .p(px(14.))
                                            .rounded(px(12.))
                                            .bg(rgb(p.chrome))
                                            .border_1()
                                            .border_color(rgb(p.line))
                                            .flex()
                                            .when(narrow, |d| d.flex_col())
                                            .gap_3()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.))
                                                            .text_size(px(14.))
                                                            .line_height(px(20.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(p.ink_soft))
                                                            .child(
                                                                Icon::new(IconName::Languages)
                                                                    .size(px(15.))
                                                                    .text_color(rgb(p.accent)),
                                                            )
                                                            .child("文本模型"),
                                                    )
                                                    .child(self.settings_input(
                                                        &self.text_model_input,
                                                        window,
                                                        cx,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.))
                                                            .text_size(px(14.))
                                                            .line_height(px(20.))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(rgb(p.ink_soft))
                                                            .child(
                                                                Icon::new(IconName::Image)
                                                                    .size(px(15.))
                                                                    .text_color(rgb(p.accent)),
                                                            )
                                                            .child("视觉模型"),
                                                    )
                                                    .child(self.settings_input(
                                                        &self.vision_model_input,
                                                        window,
                                                        cx,
                                                    )),
                                            ),
                                    )
                                    // Card 3: Fresh Light Theme Palette
                                    .child(
                                        div()
                                            .p(px(14.))
                                            .rounded(px(12.))
                                            .bg(rgb(p.chrome))
                                            .border_1()
                                            .border_color(rgb(p.line))
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.))
                                                    .text_size(px(14.))
                                                    .line_height(px(20.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(rgb(p.ink_soft))
                                                    .child(
                                                        Icon::new(IconName::Palette)
                                                            .size(px(15.))
                                                            .text_color(rgb(p.accent)),
                                                    )
                                                    .child("外观主题"),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap(px(8.))
                                                    .children(
                                                        THEME_PRESETS.into_iter().enumerate().map(
                                                            |(idx, preset)| {
                                                                theme_chip(
                                                                    ("settings-theme", idx),
                                                                    preset,
                                                                    self.theme == preset,
                                                                    p,
                                                                )
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        this.select_theme(
                                                                            preset, false, cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .test_support()
                                                            },
                                                        ),
                                                    ),
                                            ),
                                    ),
                            ),
                    )
                    .vertical_scrollbar(&self.settings_scroll),
            )
            // Pinned action bar — Save stays reachable even at compact heights
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .px_5()
                    .py(px(10.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.chrome))
                    .when(self.config.has_api_key(), |d| {
                        d.child(
                            Button::new("settings-cancel")
                                .label("取消")
                                .small()
                                .ghost()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.show_settings = false;
                                    this.focus_page(window, cx);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        primary_pill_btn(
                            p,
                            "settings-save",
                            IconName::Check,
                            "保存并继续",
                            false,
                        )
                        .h(px(34.))
                        .px(px(16.))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save_settings(window, cx)
                        }))
                        .test_support(),
                    ),
            )
    }
}

impl Render for PopTranslate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        div()
            .id("pop-translate")
            .test_support()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(p.surface))
            .text_color(rgb(p.ink))
            .text_size(px(13.))
            .font_weight(FontWeight::NORMAL)
            .capture_key_down(cx.listener(|this, event, window, cx| this.key(event, window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.touch()))
            .on_mouse_move(cx.listener(|this, _, _, _| this.touch()))
            .child(self.header(window, cx))
            .child(self.theme_drawer(window, cx))
            .child(self.help_drawer(window, cx))
            .when_some(self.history_panel.as_ref(), |d, panel| {
                d.child(self.history_view(panel, cx))
            })
            .when(self.history_panel.is_none() && self.show_settings, |d| {
                d.child(self.settings_view(window, cx))
            })
            .when(
                self.history_panel.is_none() && !self.show_settings && self.editing_source,
                |d| d.child(self.source_edit_view(cx)),
            )
            .when(
                self.history_panel.is_none() && !self.show_settings && !self.editing_source,
                |d| {
                    d.when(matches!(self.tab, Tab::Translate | Tab::Explain), |d| {
                        d.child(self.source_block(window, cx))
                            .child(self.result_view(window, cx))
                    })
                    .when(self.tab == Tab::Vision, |d| {
                        d.child(self.attachment(window, cx))
                    })
                    .when(matches!(self.tab, Tab::Chat | Tab::Vision), |d| {
                        d.child(self.conversation(window, cx))
                    })
                    .child(self.footer(window, cx))
                },
            )
            .child(self.notice_overlay(window, cx))
            .child(self.upload_confirmation(cx))
    }
}

// ── Entrypoint ──────────────────────────────────────────────────────────────

fn has_bold_style(style: &str) -> bool {
    let lower = style.to_lowercase();
    ["bold", "semibold", "demi", "medium", "heavy", "black"]
        .iter()
        .any(|token| lower.contains(token))
}

fn pick_preferred_family(available_lines: &str, preferred: &[&str]) -> Option<String> {
    for candidate in preferred {
        if available_lines.lines().any(|line| {
            line.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case(candidate))
        }) {
            return Some((*candidate).to_owned());
        }
    }
    None
}

fn desktop_font_family(description: &str, available_lines: &str) -> Option<String> {
    // GSettings quotes its Pango font description. Match installed names and
    // accept only size/style suffixes, preserving names such as "Noto Sans Display".
    let description = description.trim();
    let description = description
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .or_else(|| {
            description
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
        })
        .unwrap_or(description)
        .to_lowercase();
    available_lines
        .lines()
        .flat_map(|line| line.split(','))
        .map(str::trim)
        .filter(|family| !family.is_empty())
        .filter(|family| {
            let family = family.to_lowercase();
            let Some(suffix) = description.strip_prefix(&family) else {
                return false;
            };
            if !suffix.is_empty()
                && !suffix.starts_with(',')
                && !suffix.starts_with(char::is_whitespace)
            {
                return false;
            }
            suffix
                .trim_start_matches(',')
                .split_whitespace()
                .all(|part| {
                    let size = part.strip_suffix("px").unwrap_or(part).parse::<f32>();
                    size.is_ok_and(|size| size.is_finite() && size > 0.)
                        || matches!(
                            part.replace('-', "").as_str(),
                            "thin"
                                | "ultralight"
                                | "extralight"
                                | "light"
                                | "semilight"
                                | "demilight"
                                | "book"
                                | "regular"
                                | "normal"
                                | "roman"
                                | "medium"
                                | "semibold"
                                | "demibold"
                                | "bold"
                                | "ultrabold"
                                | "extrabold"
                                | "heavy"
                                | "black"
                                | "ultraheavy"
                                | "italic"
                                | "oblique"
                                | "ultracondensed"
                                | "extracondensed"
                                | "condensed"
                                | "semicondensed"
                                | "semiexpanded"
                                | "expanded"
                                | "extraexpanded"
                                | "ultraexpanded"
                                | "smallcaps"
                        )
                })
        })
        // Prefer the base family over a style-specific alias such as
        // "Maple Mono NF CN Medium", so bold and italic can use their own faces.
        .min_by_key(|family| family.len())
        .map(str::to_owned)
}

fn resolve_system_fonts(runtime: &tokio::runtime::Handle) -> (Option<String>, Option<String>) {
    // Respect the desktop's explicit font first. Generic fontconfig matches can
    // differ between a terminal and a compositor running under another locale.
    // Without a desktop preference, prefer a family with multiple weights.
    const UI_PREFS: &[&str] = &[
        "Noto Sans CJK SC",
        "Source Han Sans SC",
        "Source Han Sans CN",
        "Sarasa UI SC",
        "Sarasa Gothic SC",
        "HarmonyOS Sans SC",
        "MiSans",
        "PingFang SC",
        "Noto Sans",
    ];
    const MONO_PREFS: &[&str] = &[
        "Noto Sans Mono CJK SC",
        "Sarasa Mono SC",
        "Maple Mono NF CN",
        "JetBrains Mono",
        "Fira Code",
    ];

    let (matched, available, desktop_ui, desktop_mono) = runtime.block_on(async {
        tokio::join!(
            desktop::run(
                "fc-match",
                &["--format", "%{family}|%{style}", "sans-serif:weight=bold"],
                None,
                2,
            ),
            desktop::run("fc-list", &["--format", "%{family}|%{style}\n"], None, 2),
            desktop::run(
                "gsettings",
                &["get", "org.gnome.desktop.interface", "font-name"],
                None,
                2,
            ),
            desktop::run(
                "gsettings",
                &["get", "org.gnome.desktop.interface", "monospace-font-name"],
                None,
                2,
            ),
        )
    });
    let output_text = |result: anyhow::Result<std::process::Output>| {
        result
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let matched = output_text(matched);
    let available = output_text(available).unwrap_or_default();
    let desktop_ui = output_text(desktop_ui);
    let desktop_mono = output_text(desktop_mono);
    let families = available
        .lines()
        .filter_map(|line| line.split_once('|').map(|(family, _)| family))
        .collect::<Vec<_>>()
        .join("\n");
    let bold_families = available
        .lines()
        .filter_map(|line| line.split_once('|'))
        .filter(|(_, style)| has_bold_style(style))
        .map(|(family, _)| family)
        .collect::<Vec<_>>()
        .join("\n");

    let (default_family, has_weights) = matched
        .as_deref()
        .and_then(|s| s.split_once('|'))
        .map(|(fam, style)| {
            let first = fam.split(',').next().unwrap_or("").trim().to_owned();
            let multi = has_bold_style(style);
            (if first.is_empty() { None } else { Some(first) }, multi)
        })
        .unwrap_or((None, false));

    let ui_font = desktop_ui
        .as_deref()
        .and_then(|description| desktop_font_family(description, &families))
        .or_else(|| {
            if has_weights {
                default_family
            } else {
                pick_preferred_family(&bold_families, UI_PREFS).or(default_family)
            }
        });
    let mono_font = desktop_mono
        .as_deref()
        .and_then(|description| desktop_font_family(description, &families))
        .or_else(|| pick_preferred_family(&bold_families, MONO_PREFS));
    (ui_font, mono_font)
}

fn start_initial_request(
    config: &Config,
    service: &Service,
    runtime: &tokio::runtime::Handle,
    source: &str,
    tab: Tab,
) -> Option<(Request, RequestTask)> {
    if !config.has_api_key()
        || source.trim().is_empty()
        || source.chars().count() > Request::TEXT_CONFIRMATION_LIMIT
        || !matches!(tab, Tab::Translate | Tab::Explain)
    {
        return None;
    }
    let request = Request {
        tab,
        source: source.into(),
        model: config.model.clone(),
        ..Request::default()
    };
    let task = service.start(config.clone(), request.clone(), runtime);
    Some((request, task))
}

pub fn run(
    config: Config,
    directory: PathBuf,
    runtime: tokio::runtime::Handle,
    source: String,
    tab: Tab,
    screenshot: Option<Screenshot>,
) -> anyhow::Result<()> {
    let startup = Instant::now();
    let history = match History::open(&directory) {
        Ok(h) => Some(Arc::new(h)),
        Err(e) => {
            tracing::warn!(
                "无法打开缓存：{}",
                crate::api::sanitize_error(&e.to_string())
            );
            None
        }
    };
    let service = Service { history };
    // Short text can start before the window opens. Long text must wait for
    // the mounted UI to obtain explicit upload confirmation.
    let initial_request = start_initial_request(&config, &service, &runtime, &source, tab);
    tracing::debug!(
        elapsed_ms = startup.elapsed().as_millis(),
        "startup: backend ready"
    );
    let (system_font, mono_font) = resolve_system_fonts(&runtime);
    tracing::debug!(
        elapsed_ms = startup.elapsed().as_millis(),
        ?system_font,
        ?mono_font,
        "startup: system font resolved"
    );
    let startup_error = std::rc::Rc::new(std::cell::RefCell::new(None));
    let error_for_app = startup_error.clone();
    let application = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    tracing::debug!(
        elapsed_ms = startup.elapsed().as_millis(),
        "startup: platform initialized"
    );
    application.run(move |cx| {
        gpui_kit::init(cx);
        tracing::debug!(
            elapsed_ms = startup.elapsed().as_millis(),
            "startup: components initialized"
        );
        let initial_theme = ThemePreset::from_id(&config.theme);
        apply_theme(
            cx,
            initial_theme,
            system_font.as_deref(),
            mono_font.as_deref(),
            true,
        );
        let bounds = Bounds::centered(None, size(px(680.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(400.), px(300.))),
            app_id: Some("com.translate.popup".into()),
            titlebar: Some(TitlebarOptions {
                title: Some("Pop Translate".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        if let Err(e) = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                PopTranslate::new(
                    config,
                    directory,
                    service,
                    runtime,
                    source,
                    tab,
                    screenshot,
                    initial_request,
                    window,
                    cx,
                )
            })
        }) {
            *error_for_app.borrow_mut() = Some(format!("创建窗口失败：{e}"));
            cx.quit();
        } else {
            // Prewarm secondary font faces (Bold, Italic, Mono) one by one off the UI
            // thread right after first paint so the very first switch between Translate
            // and Explain never stalls on cold cosmic-text fontdb fallback scans.
            let text_system = cx.text_system().clone();
            let warm_ui = system_font.clone();
            let warm_mono = mono_font.clone();
            cx.background_executor()
                .spawn(async move {
                    smol::Timer::after(Duration::from_millis(120)).await;
                    let mut faces = Vec::new();
                    if let Some(fam) = warm_ui {
                        for weight in [
                            FontWeight::NORMAL,
                            FontWeight::MEDIUM,
                            FontWeight::SEMIBOLD,
                            FontWeight::BOLD,
                        ] {
                            let mut f = font(fam.clone());
                            f.weight = weight;
                            faces.push(f);
                        }
                        let mut italic = font(fam);
                        italic.style = FontStyle::Italic;
                        faces.push(italic);
                    }
                    if let Some(fam) = warm_mono {
                        for weight in [FontWeight::NORMAL, FontWeight::SEMIBOLD, FontWeight::BOLD] {
                            let mut f = font(fam.clone());
                            f.weight = weight;
                            faces.push(f);
                        }
                    }
                    for face in faces {
                        text_system.prewarm_fonts(&[face]);
                        smol::Timer::after(Duration::from_millis(20)).await;
                    }
                })
                .detach();
        }
        tracing::debug!(
            elapsed_ms = startup.elapsed().as_millis(),
            "startup: window constructed"
        );
    });
    if let Some(error) = startup_error.borrow_mut().take() {
        anyhow::bail!(error);
    }
    Ok(())
}

// ── Headless UI & Asset Tests ───────────────────────────────────────────────

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    // GPUI re-exports its `test` macro; its expansion needs the builtin attribute.
    use core::prelude::v1::test;
    use gpui_kit::test::TestWindowExt;

    fn mount(
        cx: &mut TestAppContext,
        width: f32,
        height: f32,
    ) -> (
        AnyWindowHandle,
        Entity<PopTranslate>,
        tokio::runtime::Runtime,
        tempfile::TempDir,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            apply_theme(cx, ThemePreset::Lavender, None, None, true);
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        let d = tempfile::tempdir().unwrap();
        let path = d.path().to_owned();
        let config = Config {
            api_key: "test-not-a-real-key".into(),
            api_url: "http://127.0.0.1:1".into(),
            ..Config::default()
        };
        let mut app = None;
        let w = cx.open_window(size(px(width), px(height)), |window, cx| {
            let entity = cx.new(|cx| {
                PopTranslate::new(
                    config,
                    path,
                    Service { history: None },
                    handle,
                    String::new(),
                    Tab::Translate,
                    None,
                    None,
                    window,
                    cx,
                )
            });
            app = Some(entity.clone());
            gpui_kit::base::Root::new(entity, window, cx)
        });
        let w: AnyWindowHandle = w.into();
        cx.run_until_parked();
        w.update(cx, |_, window, cx| window.render_frame(cx))
            .unwrap();
        (w, app.unwrap(), runtime, d)
    }

    #[gpui_kit::test]
    fn long_startup_text_waits_for_confirmation_and_escape_preserves_source(
        cx: &mut TestAppContext,
    ) {
        let (w, app, rt, _d) = mount(cx, 400., 300.);
        app.update(cx, |s, cx| {
            s.source = "你".repeat(1001);
            assert!(
                start_initial_request(&s.config, &s.service, rt.handle(), &s.source, s.tab)
                    .is_none()
            );
            s.ensure_result(cx);
            assert_eq!(s.pending_upload.as_ref().unwrap().characters, 1001);
            assert!(s.pages[0].job.is_none());
            assert!(!s.pages[0].state.loading);
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let card = window.find("upload-confirmation-card").bounds();
            assert!(card.origin.x >= px(0.) && card.origin.y >= px(0.));
            assert!(card.right() <= px(400.) && card.bottom() <= px(300.));
            window.click(("tab", 1usize), cx);
            window.press("s", cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert_eq!(s.tab, Tab::Translate);
            assert!(s.pending_upload.is_some());
            assert!(s.pages.iter().all(|page| page.job.is_none()));
        });
        w.update(cx, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.pending_upload.is_none());
            assert_eq!(s.source, "你".repeat(1001));
            assert!(s.pages.iter().all(|page| page.job.is_none()));
        });
    }

    #[gpui_kit::test]
    fn long_text_confirmation_accepts_enter(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 300.);
        app.update(cx, |s, cx| {
            s.source = "你".repeat(1001);
            s.ensure_result(cx);
            assert!(s.pending_upload.is_some());
            assert!(s.pages[0].job.is_none());
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.pending_upload.is_none());
            assert!(s.pages[0].job.is_some());
            assert!(s.pages[0].state.loading);
        });
    }

    #[gpui_kit::test]
    fn exactly_one_thousand_characters_do_not_require_confirmation(cx: &mut TestAppContext) {
        let (_w, app, _rt, _d) = mount(cx, 680., 600.);
        app.update(cx, |s, cx| {
            s.source = "你".repeat(1000);
            s.ensure_result(cx);
            assert!(s.pending_upload.is_none());
            assert!(s.pages[0].job.is_some());
        });
    }

    #[gpui_kit::test]
    fn long_chat_draft_is_retained_until_explicit_confirmation(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        let input = "🌏".repeat(1001);
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.switch_tab(Tab::Chat, window, cx);
                s.composer
                    .update(cx, |v, cx| v.set_value(input.clone(), window, cx));
                s.send(window, cx);
                assert!(s.pages[2].state.entries.is_empty());
                assert!(s.pages[2].job.is_none());
                assert_eq!(s.composer.read(cx).value().as_str(), input);
            });
            window.render_frame(cx);
            window.click("upload-cancel", cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.pending_upload.is_none());
            assert_eq!(s.composer.read(cx).value().as_str(), input);
            assert!(s.pages[2].state.entries.is_empty());
        });
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| s.send(window, cx));
            window.render_frame(cx);
            window.click("upload-confirm", cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.pending_upload.is_none());
            assert!(s.composer.read(cx).value().is_empty());
            assert_eq!(s.pages[2].state.entries[0].content, input);
            assert!(s.pages[2].job.is_some());
        });
    }

    #[gpui_kit::test]
    fn cancelling_long_message_edit_and_replay_preserves_existing_replies(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.switch_tab(Tab::Chat, window, cx);
                s.pages[2].state.entries = vec![
                    Entry::user("你".repeat(1001)),
                    Entry {
                        role: "assistant".into(),
                        content: "原来的回复".into(),
                        ..Entry::default()
                    },
                ];
                s.pages[2].sync_rows(cx);
                s.regenerate(cx);
                assert!(s.pending_upload.is_some());
                assert_eq!(s.pages[2].state.entries[1].content, "原来的回复");
                s.cancel_upload(window, cx);
                s.edit_message(0, window, cx);
                s.message_editor
                    .update(cx, |v, cx| v.set_value("新".repeat(1001), window, cx));
                s.apply_message(window, cx);
                assert!(s.pending_upload.is_some());
                assert_eq!(s.pages[2].state.entries[0].content, "你".repeat(1001));
                assert_eq!(s.pages[2].state.entries[1].content, "原来的回复");
            });
            window.press("escape", cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.pending_upload.is_none());
            assert_eq!(s.editing_message, Some((Tab::Chat, 0)));
            assert_eq!(
                s.message_editor.read(cx).value().as_str(),
                "新".repeat(1001)
            );
            assert_eq!(s.pages[2].state.entries[1].content, "原来的回复");
            assert!(s.pages[2].job.is_none());
        });
    }

    #[gpui_kit::test]
    fn all_pages_fit_narrow_window_and_keep_footer_visible(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        for (n, tab) in TABS.into_iter().enumerate() {
            w.update(cx, |_, window, cx| {
                window.click(("tab", n), cx);
                window.render_frame(cx);
                let bounds = window.find("footer").bounds();
                assert!(bounds.origin.y >= px(0.));
                assert!(
                    bounds.bottom() <= window.viewport_size().height + px(1.),
                    "footer clipped on {tab:?}: {bounds:?}"
                );
                assert!(bounds.size.width <= px(400.));
            })
            .unwrap();
            cx.read(|cx| {
                assert_eq!(app.read(cx).tab, tab);
            });
        }
    }

    #[gpui_kit::test]
    fn global_shortcuts_do_not_consume_input_text(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            window.press("c", cx);
            window.input("你好，世界🌏", cx);
            window.press("s", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert_eq!(app.read(cx).tab, Tab::Chat);
        });
        cx.read(|cx| {
            assert!(app.read(cx).composer.read(cx).value().contains("你好"));
        });
    }

    #[gpui_kit::test]
    fn setup_validation_and_password_masking(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        app.update(cx, |s, cx| {
            s.show_settings = true;
            cx.notify();
        });
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.key_input.update(cx, |i, cx| i.set_value("", window, cx))
            });
            window.render_frame(cx);
            window.click("settings-save", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert!(app.read(cx).show_settings);
        });
        cx.read(|cx| {
            assert!(app.read(cx).notice.as_deref().unwrap().contains("API Key"));
        });
        w.update(cx, |_, window, cx| {
            window.click("reveal-key", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert!(app.read(cx).show_key);
        });
    }

    #[gpui_kit::test]
    fn long_markdown_scrolls_without_displacing_footer(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        let text = "# 标题\n\n正文 **加粗** 与中文换行。\n\n```rust\nfn example() { println!(\"long code line\"); }\n```\n\n"
            .repeat(35);
        app.update(cx, |s, cx| {
            s.tab = Tab::Explain;
            s.source = "原文".repeat(100);
            s.pages[1].state.result = text.clone();
            s.pages[1].body.update(cx, |v, cx| v.set_text(&text, cx));
            cx.notify();
        });
        cx.run_until_parked();
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            let footer = window.find("footer").bounds();
            assert!(footer.bottom() <= px(601.));
            assert!(window.find(("result-scroll", 1usize)).bounds().size.height > px(100.));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn source_edit_and_cancel_restore_reading_view(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            window.click("edit-source", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert!(app.read(cx).editing_source);
        });
        w.update(cx, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.read(|cx| {
            assert!(!app.read(cx).editing_source);
        });
        cx.read(|cx| {
            assert!(app.read(cx).source.is_empty());
        });
    }

    #[gpui_kit::test]
    fn stop_keeps_partial_reply_and_removes_empty_assistant(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        app.update(cx, |s, cx| {
            s.tab = Tab::Chat;
            s.pages[2].state.entries.push(Entry::user("你好".into()));
            let id = s.pages[2].state.begin(true);
            s.pages[2].sync_rows(cx);
            s.on_event(2, id, Event::Delta("部分回复".into()), cx);
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click("stop", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert!(!app.read(cx).pages[2].state.loading);
        });
        cx.read(|cx| {
            assert_eq!(app.read(cx).pages[2].state.entries[1].content, "部分回复");
        });
    }

    #[gpui_kit::test]
    fn clear_button_removes_all_context_and_returns_empty_state(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        app.update(cx, |s, cx| {
            s.tab = Tab::Chat;
            s.pages[0].state.result = "old translation".into();
            s.pages[2].state.entries.push(Entry::user("hi".into()));
            s.pages[2].sync_rows(cx);
            cx.notify();
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click("clear-chat", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert!(
                app.read(cx)
                    .pages
                    .iter()
                    .all(|p| p.state.entries.is_empty() && p.state.result.is_empty())
            );
        });
        cx.read(|cx| {
            assert!(!app.read(cx).pages[2].state.include_context);
        });
    }

    #[gpui_kit::test]
    fn help_opens_and_closes_with_escape(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| window.click("help", cx))
            .unwrap();
        cx.read(|cx| {
            assert!(app.read(cx).show_help);
        });
        w.update(cx, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.read(|cx| {
            assert!(!app.read(cx).show_help);
        });
    }

    #[gpui_kit::test]
    fn history_opens_a_cached_record_and_returns_to_the_active_page(cx: &mut TestAppContext) {
        let (w, app, _rt, d) = mount(cx, 400., 300.);
        let history = History::open(d.path()).unwrap();
        history
            .save("Archived source", "历史译文", "test-model", "translate:v2")
            .unwrap();
        app.update(cx, |s, _| {
            s.service.history = Some(Arc::new(history));
            s.source = "Current source".into();
            s.pages[0].state.begin(false);
        });
        w.update(cx, |_, window, cx| {
            assert!(window.find("close").bounds().right() <= px(400.));
            window.click("history", cx);
        })
        .unwrap();

        cx.run_until_parked();

        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find(("history-row", 0usize)).bounds().size.width >= px(399.));
            window.click(("history-row", 0usize), cx);
            window.render_frame(cx);
            assert!(window.find("history-detail").bounds().size.height > px(100.));
            window.press("escape", cx);
            window.render_frame(cx);
            assert!(window.find(("history-row", 0usize)).bounds().size.height > px(0.));
            window.press("escape", cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.history_panel.is_none());
            assert_eq!(s.source, "Current source");
            assert!(s.pages[0].state.loading);
        });
    }

    #[gpui_kit::test]
    fn model_enter_commits_without_sending_chat_draft(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.switch_tab(Tab::Chat, window, cx);
                s.composer
                    .update(cx, |v, cx| v.set_value("保留草稿", window, cx));
                s.model_input.update(cx, |v, cx| {
                    v.set_value("custom-model", window, cx);
                    v.focus(window, cx)
                });
            });
            window.render_frame(cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.read(|cx| {
            let s = app.read(cx);
            assert_eq!(s.pages[2].state.model, "custom-model");
            assert_eq!(s.composer.read(cx).value(), "保留草稿");
            assert!(s.pages[2].state.entries.is_empty());
        });
    }

    #[gpui_kit::test]
    fn switching_tabs_applies_nonempty_source_draft(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        w.update(cx, |_, window, cx| {
            window.click("edit-source", cx);
            app.update(cx, |s, cx| {
                s.source_editor
                    .update(cx, |v, cx| v.set_value("新的原文", window, cx))
            });
            window.click(("tab", 2usize), cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert_eq!(app.read(cx).source, "新的原文");
            assert!(!app.read(cx).editing_source);
        });
    }

    #[gpui_kit::test]
    fn shift_enter_inserts_a_newline_without_submitting(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        w.update(cx, |_, window, cx| {
            window.press("c", cx);
            window.input("第一行", cx);
            window.press("shift-enter", cx);
            window.input("第二行", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert_eq!(app.read(cx).composer.read(cx).value(), "第一行\n第二行");
            assert!(app.read(cx).pages[2].state.entries.is_empty());
        });
    }

    #[gpui_kit::test]
    fn short_vision_window_keeps_composer_controls_visible(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 300.);
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.switch_tab(Tab::Vision, window, cx);
                s.screenshot = Some(
                    Screenshot::existing(PathBuf::from(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/screenshot_v3.png"
                    )))
                    .unwrap(),
                );
                s.preview = true;
                s.composer
                    .update(cx, |v, cx| v.set_value("一行\n".repeat(10), window, cx));
                cx.notify();
            });
            window.render_frame(cx);
            let footer = window.find("footer").bounds();
            assert!(footer.origin.y >= px(0.));
            assert!(
                footer.bottom() <= px(301.),
                "footer outside small viewport: {footer:?}"
            );
        })
        .unwrap();
    }

    #[test]
    fn header_icon_assets_are_available() {
        for icon in [
            IconName::Languages,
            IconName::BookOpenText,
            IconName::MessageCircle,
            IconName::Image,
            IconName::Sparkles,
            IconName::Brain,
            IconName::Copy,
            IconName::Check,
            IconName::Search,
            IconName::Pencil,
            IconName::RotateCw,
            IconName::SendHorizontal,
            IconName::Square,
            IconName::Eraser,
            IconName::Link2,
            IconName::Palette,
            IconName::Pin,
            IconName::Clock,
            IconName::ArrowLeft,
            IconName::Settings,
            IconName::Keyboard,
            IconName::X,
            IconName::ChevronDown,
            IconName::ChevronRight,
            IconName::Eye,
            IconName::EyeOff,
            IconName::Camera,
            IconName::Cpu,
            IconName::SlidersHorizontal,
            IconName::Key,
            IconName::Globe,
            IconName::CircleAlert,
            IconName::Info,
            IconName::ArrowLeftRight,
        ] {
            assert!(
                gpui_kit::assets::AllAssets
                    .load(&icon.path())
                    .unwrap()
                    .is_some(),
                "missing icon asset for {icon:?}"
            );
        }
    }

    #[gpui_kit::test]
    fn shortcuts_respect_focus_before_the_next_render(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.switch_tab(Tab::Chat, window, cx);
                assert!(s.input_focused(window, cx));
                s.key(
                    &KeyDownEvent {
                        keystroke: Keystroke::parse("s").unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    },
                    window,
                    cx,
                );
                assert_eq!(s.tab, Tab::Chat);
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn short_translation_window_keeps_a_full_output_line_visible(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 300.);
        app.update(cx, |s, cx| {
            s.source = "A long source sentence that wraps over several lines. ".repeat(8);
            s.pages[0].state.result = "译文应当保留完整的一行阅读空间。".repeat(5);
            cx.notify();
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let reading_area = window.find(("result-scroll", 0usize)).bounds();
            assert!(
                reading_area.size.height >= px(TRANSLATION_LINE_HEIGHT + 26.),
                "output line and vertical padding do not fit: {reading_area:?}"
            );
            assert!(window.find("footer").bounds().bottom() <= px(301.));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn source_expansion_uses_wrapped_height_and_preserves_footer(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 300.);
        app.update(cx, |s, cx| {
            s.source = "中".repeat(200);
            cx.notify()
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.read(|cx| assert!(app.read(cx).source_overflow));
        w.update(cx, |_, window, cx| {
            window.click("expand-source", cx);
            window.render_frame(cx);
            assert!(window.find("source-preview").bounds().size.height <= px(76.));
            assert!(window.find("footer").bounds().bottom() <= px(301.));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn streaming_stays_at_start_when_content_outgrows_viewport(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        for i in 0..4 {
            let mut generation = 0;
            app.update(cx, |s, cx| {
                s.tab = TABS[i];
                generation = s.pages[i].state.begin(i >= 2);
                s.pages[i].sync_rows(cx);
                s.on_event(i, generation, Event::Delta("回复开头。\n\n".into()), cx);
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| window.render_frame(cx))
                .unwrap();
            app.update(cx, |s, cx| {
                s.on_event(
                    i,
                    generation,
                    Event::Delta("后续段落内容。\n\n".repeat(100)),
                    cx,
                );
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
            })
            .unwrap();
            cx.read(|cx| {
                let page = &app.read(cx).pages[i];
                assert!(page.scroll.max_offset().y > px(200.), "page {i}");
                assert_eq!(page.scroll.offset().y, px(0.), "page {i}");
            });
        }
    }

    #[gpui_kit::test]
    fn streaming_preserves_manual_scroll_even_near_the_bottom(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        for i in 0..4 {
            let mut generation = 0;
            app.update(cx, |s, cx| {
                s.tab = TABS[i];
                generation = s.pages[i].state.begin(i >= 2);
                s.pages[i].sync_rows(cx);
                s.on_event(
                    i,
                    generation,
                    Event::Delta("段落内容。\n\n".repeat(100)),
                    cx,
                );
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| window.render_frame(cx))
                .unwrap();
            let mut chosen_offset = Point::default();
            app.update(cx, |s, cx| {
                chosen_offset = point(px(0.), -s.pages[i].scroll.max_offset().y + px(20.));
                assert!(chosen_offset.y < px(-200.));
                s.pages[i].scroll.set_offset(chosen_offset);
                s.on_event(
                    i,
                    generation,
                    Event::Delta("更多段落内容。\n\n".repeat(10)),
                    cx,
                );
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
            })
            .unwrap();
            cx.read(|cx| {
                assert_eq!(
                    app.read(cx).pages[i].scroll.offset(),
                    chosen_offset,
                    "page {i}"
                )
            });
        }
    }

    #[gpui_kit::test]
    fn new_results_reset_to_start_and_chat_replies_scroll_into_view_once(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        for i in 0..4 {
            app.update(cx, |s, cx| {
                s.tab = TABS[i];
                let id = s.pages[i].state.begin(i >= 2);
                s.pages[i].sync_rows(cx);
                s.on_event(i, id, Event::Delta("之前的回复。\n\n".repeat(100)), cx);
                s.on_event(i, id, Event::Done, cx);
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| window.render_frame(cx))
                .unwrap();
            app.update(cx, |s, cx| {
                s.pages[i].scroll.set_offset(point(px(0.), px(-120.)));
                let mut request = s.request(TABS[i]);
                request.input = "新的问题".into();
                let action = if i >= 2 {
                    RequestAction::Send
                } else {
                    RequestAction::None
                };
                s.launch_request(request, action, None, cx);
                // Drive deterministic events instead of the loopback transport.
                s.pages[i].receive = None;
                s.pages[i].job.take().unwrap().abort();
                let id = s.pages[i].state.request_id;
                // A fast response can already overflow before its first frame.
                s.on_event(i, id, Event::Delta("新回复的开头。\n\n".repeat(100)), cx);
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.render_frame(cx);
            })
            .unwrap();
            let mut start_offset = Point::default();
            cx.read(|cx| {
                let page = &app.read(cx).pages[i];
                start_offset = page.scroll.offset();
                if i < 2 {
                    assert_eq!(start_offset.y, px(0.), "page {i}");
                } else {
                    assert!(start_offset.y < px(-200.), "page {i}");
                    assert!(
                        -start_offset.y < page.scroll.max_offset().y - px(200.),
                        "page {i}: new reply scrolled to its end"
                    );
                    assert!(page.pending_reply_scroll.is_none());
                }
            });
            if i >= 2 {
                w.update(cx, |_, window, _| {
                    let reply = window.find(("message", 2usize)).bounds();
                    let viewport = window.find(("chat-scroll", i)).bounds();
                    assert!(
                        reply.top() >= viewport.top()
                            && reply.top() + px(BODY_LINE_HEIGHT) <= viewport.bottom(),
                        "page {i}: reply {reply:?}, viewport {viewport:?}"
                    );
                })
                .unwrap();
            }
            app.update(cx, |s, cx| {
                let id = s.pages[i].state.request_id;
                s.on_event(i, id, Event::Delta("后续生成内容。\n\n".repeat(10)), cx);
                s.on_event(i, id, Event::Done, cx);
            });
            cx.run_until_parked();
            w.update(cx, |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.read(|cx| assert_eq!(app.read(cx).pages[i].scroll.offset(), start_offset));
        }
    }

    #[gpui_kit::test]
    fn streaming_preserves_scroll_when_reading_earlier_content(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 400., 600.);
        let mut generation = 0;
        app.update(cx, |s, cx| {
            s.tab = Tab::Explain;
            generation = s.pages[1].state.begin(false);
            s.on_event(
                1,
                generation,
                Event::Delta("段落内容。\n\n".repeat(100)),
                cx,
            );
        });
        cx.run_until_parked();
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
        })
        .unwrap();
        app.update(cx, |s, cx| {
            s.pages[1].scroll.set_offset(point(px(0.), px(-120.)));
            s.on_event(1, generation, Event::Delta("更多内容。".into()), cx);
            assert_eq!(s.pages[1].scroll.offset().y, px(-120.));
        });
        cx.run_until_parked();
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
        })
        .unwrap();
        cx.read(|cx| assert_eq!(app.read(cx).pages[1].scroll.offset().y, px(-120.)));
    }

    #[gpui_kit::test]
    fn chat_and_vision_keep_separate_composer_drafts(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            app.update(cx, |s, cx| {
                s.switch_tab(Tab::Chat, window, cx);
                s.composer
                    .update(cx, |v, cx| v.set_value("对话草稿", window, cx));
                s.switch_tab(Tab::Vision, window, cx);
                assert!(s.composer.read(cx).value().is_empty());
                s.composer
                    .update(cx, |v, cx| v.set_value("截图草稿", window, cx));
                s.switch_tab(Tab::Chat, window, cx);
                assert_eq!(s.composer.read(cx).value(), "对话草稿");
                s.switch_tab(Tab::Vision, window, cx);
                assert_eq!(s.composer.read(cx).value(), "截图草稿");
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn closing_settings_restores_page_focus_and_shortcuts(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            window.click("settings", cx);
            window.press("escape", cx);
            window.press("c", cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert!(!app.read(cx).show_settings);
            assert_eq!(app.read(cx).tab, Tab::Chat);
        });
    }

    #[gpui_kit::test]
    fn floating_notice_does_not_shift_footer_or_scroll_layout(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        let before_footer = w
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.find("footer").bounds()
            })
            .unwrap();
        app.update(cx, |s, cx| {
            s.show_notice("已复制到剪贴板", NoticeKind::Success, None, cx);
        });
        let after_footer = w
            .update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.find("footer").bounds()
            })
            .unwrap();
        assert_eq!(before_footer, after_footer);
    }

    #[gpui_kit::test]
    fn thinking_panel_toggles_and_measures_tab_pills(cx: &mut TestAppContext) {
        let (w, app, _rt, _d) = mount(cx, 680., 600.);
        app.update(cx, |s, cx| {
            s.source = "hello".into();
            let id = s.pages[0].state.begin(false);
            s.on_event(0, id, Event::Reasoning("推理步骤".into()), cx);
            s.on_event(0, id, Event::Delta("你好".into()), cx);
            s.on_event(0, id, Event::Done, cx);
        });
        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            window.click(("result-reasoning", 0usize), cx);
        })
        .unwrap();
        cx.read(|cx| {
            let s = app.read(cx);
            assert!(s.pages[0].reason_expanded);
            assert!(s.tab_rects.is_some());
        });
    }

    #[test]
    fn font_selection_prefers_multi_weight_families() {
        assert!(!has_bold_style("Regular"));
        assert!(!has_bold_style("Light"));
        assert!(has_bold_style("Bold"));
        assert!(has_bold_style("SemiBold Italic"));
        assert!(has_bold_style("Medium"));

        let fc_list = "\
WenQuanYi Zen Hei
Noto Sans CJK TC
Noto Sans CJK SC
等距更纱黑体 SC,Sarasa Mono SC
";
        assert_eq!(
            pick_preferred_family(fc_list, &["Source Han Sans SC", "Noto Sans CJK SC"]),
            Some("Noto Sans CJK SC".to_owned())
        );
        assert_eq!(
            pick_preferred_family(fc_list, &["Sarasa Mono SC", "JetBrains Mono"]),
            Some("Sarasa Mono SC".to_owned())
        );
        assert_eq!(pick_preferred_family(fc_list, &["Missing Font"]), None);
    }

    #[test]
    fn desktop_font_descriptions_preserve_family_names_and_ignore_size_and_style() {
        let families = "Maple Mono\nMaple Mono NF CN\nMaple Mono NF CN Medium\nNoto Sans\nNoto Sans Display\n文泉驿正黑,WenQuanYi Zen Hei";
        for description in [
            "'Maple Mono NF CN Medium 11'",
            "Maple Mono NF CN, Medium 11",
            "\"Maple Mono NF CN Bold Italic 10.5\"",
            "maple mono nf cn 14px",
        ] {
            assert_eq!(
                desktop_font_family(description, families).as_deref(),
                Some("Maple Mono NF CN"),
                "description: {description}"
            );
        }
        assert_eq!(
            desktop_font_family("Noto Sans Display 11", families).as_deref(),
            Some("Noto Sans Display")
        );
        assert_eq!(
            desktop_font_family("文泉驿正黑 11", families).as_deref(),
            Some("文泉驿正黑")
        );
    }

    #[test]
    fn unavailable_desktop_fonts_do_not_match_partial_family_names() {
        let families = "Maple Mono\nMaple Mono NF CN\nNoto Sans";
        for description in [
            "",
            "'Missing Font 11'",
            "Noto Sans CJK SC 11",
            "Maple Monolith 12",
        ] {
            assert_eq!(desktop_font_family(description, families), None);
        }
    }

    #[gpui_kit::test]
    fn theme_picker_switches_and_persists_fresh_themes(cx: &mut TestAppContext) {
        let (w, app, _rt, dir) = mount(cx, 680., 600.);
        w.update(cx, |_, window, cx| {
            window.click("theme-picker", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(220));
        cx.read(|cx| assert!(app.read(cx).show_theme_picker));

        w.update(cx, |_, window, cx| {
            window.render_frame(cx);
            window.click(("theme-opt", 1usize), cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.read(|cx| {
            assert_eq!(app.read(cx).theme, ThemePreset::Aqua);
            assert_eq!(app.read(cx).config.theme, "aqua");
        });
        let saved = Config::load_with_env(dir.path(), &std::collections::HashMap::new());
        assert_eq!(saved.theme, "aqua");

        w.update(cx, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.read(|cx| assert!(!app.read(cx).show_theme_picker));
    }

    #[test]
    fn coalesce_events_merges_consecutive_deltas_and_preserves_order() {
        let (tx, rx) = async_channel::unbounded();
        tx.try_send(Event::Reasoning("步骤2".into())).unwrap();
        tx.try_send(Event::Delta("你".into())).unwrap();
        tx.try_send(Event::Delta("好".into())).unwrap();
        tx.try_send(Event::Delta("！".into())).unwrap();
        tx.try_send(Event::Done).unwrap();

        let (batch, terminal) = coalesce_events(Event::Reasoning("步骤1".into()), &rx);
        assert!(terminal);
        assert_eq!(
            batch,
            vec![
                Event::Reasoning("步骤1步骤2".into()),
                Event::Delta("你好！".into()),
                Event::Done,
            ]
        );
    }
}
