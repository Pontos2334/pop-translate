use crate::{
    api::Event,
    cli::Tab,
    config::Config,
    desktop::{self, Screenshot},
    history::{History, HistoryEntry},
    markdown::{MarkdownAction, MarkdownDoc, MarkdownStyle},
    screenshot_preview,
    service::{Request, RequestTask, Service},
    state::{Entry, PageState},
};
use cpui::{
    App, Appearance, Bitmap, Color, CursorIcon, FontSet, FontSpec, FontWeight, Gradient, IconName,
    Key, Motion, Options, Place, Rect, Response, Scrollbar, Shortcut, Sizing, Theme, Ui, Waker,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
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
const SOURCE_FONT_SIZE: f32 = 12.0;
const SOURCE_LINE_HEIGHT: f32 = 24.0;
const TRANSLATION_FONT_SIZE: f32 = 16.0;
const TRANSLATION_LINE_HEIGHT: f32 = 34.0;
const BODY_FONT_SIZE: f32 = 15.0;
const BODY_LINE_HEIGHT: f32 = 28.0;

// ── Pure White Studio Palette ───────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Palette {
    surface: u32,
    source_bg: u32,
    chrome: u32,
    code_header: u32,
    canvas: u32,
    canvas_hover: u32,
    ink: u32,
    ink_soft: u32,
    muted: u32,
    faint: u32,
    line: u32,
    line_soft: u32,
    line_strong: u32,
    primary: u32,
    primary_top: u32,
    primary_hover: u32,
    primary_active: u32,
    accent: u32,
    accent_soft: u32,
    accent_soft_hover: u32,
    accent_line: u32,
    accent_ring: u32,
}

const WHITE_PALETTE: Palette = Palette {
    surface: 0xffffff,
    source_bg: 0xfafafc,
    chrome: 0xffffff,
    code_header: 0xf4f5f9,
    canvas: 0xf2f3f7,
    canvas_hover: 0xe8eaf1,
    ink: 0x111318,
    ink_soft: 0x3a3f4b,
    muted: 0x6b7280,
    faint: 0x949ba9,
    line: 0xe4e6ee,
    line_soft: 0xf0f1f5,
    line_strong: 0xcfd4df,
    primary: 0x181a20,
    primary_top: 0x272a35,
    primary_hover: 0x2b2e3a,
    primary_active: 0x0e0f13,
    accent: 0x2563eb,
    accent_soft: 0xeff5ff,
    accent_soft_hover: 0xe1ecff,
    accent_line: 0xbfdbfe,
    accent_ring: 0x3b82f6,
};

fn white_cpui_theme() -> Theme {
    let p = WHITE_PALETTE;
    Theme {
        background: Color::hex(p.surface),
        foreground: Color::hex(p.ink),
        surface: Color::hex(p.surface),
        muted: Color::hex(p.canvas),
        muted_foreground: Color::hex(p.muted),
        border: Color::hex(p.line),
        border_strong: Color::hex(p.line_strong),
        accent: Color::hex(p.primary),
        accent_hover: Color::hex(p.primary_hover),
        accent_active: Color::hex(p.primary_active),
        accent_foreground: Color::hex(0xffffff),
        secondary: Color::hex(p.canvas),
        secondary_foreground: Color::hex(p.ink_soft),
        danger: Color::hex(DANGER),
        danger_hover: Color::hex(DANGER_HOVER),
        danger_active: Color::hex(0x991b1b),
        danger_foreground: Color::hex(0xffffff),
        success: Color::hex(SUCCESS),
        success_foreground: Color::hex(0xffffff),
        ring: Color::hex(p.accent_ring).alpha(0.30),
        selection: Color::hex(p.accent_soft),
        tooltip: Color::hex(p.primary),
        tooltip_foreground: Color::hex(0xffffff),
        shadow: Color::hex(p.ink).alpha(0.08),
        scrim: Color::hex(0x0f172a).alpha(0.38),
        radius_sm: 6.0,
        radius: 9.0,
        radius_lg: 12.0,
        ..Theme::light().with_font_size(14.0)
    }
}

const SUCCESS: u32 = 0x047857;
const SUCCESS_SOFT: u32 = 0xecfdf5;
const SUCCESS_LINE: u32 = 0xa7f3d0;

const DANGER: u32 = 0xdc2626;
const DANGER_HOVER: u32 = 0xb91c1c;
const DANGER_SOFT: u32 = 0xfef2f2;
const DANGER_LINE: u32 = 0xfecaca;

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Info,
    Success,
    Error,
}

fn tab_icon(tab: Tab) -> IconName {
    match tab {
        Tab::Auto | Tab::Translate => IconName::Type,
        Tab::Explain => IconName::FileText,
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

fn markdown_style(p: Palette, font_size: f32, line_height: f32) -> MarkdownStyle {
    MarkdownStyle {
        ink: Color::hex(p.ink),
        ink_soft: Color::hex(p.ink_soft),
        muted: Color::hex(p.muted),
        surface: Color::hex(p.surface),
        source_bg: Color::hex(p.source_bg),
        chrome: Color::hex(p.code_header),
        line: Color::hex(p.line),
        line_soft: Color::hex(p.line_soft),
        accent: Color::hex(p.accent),
        accent_soft: Color::hex(p.accent_soft),
        accent_line: Color::hex(p.accent_line),
        font_size,
        line_height,
    }
}

fn pill_motion() -> Motion {
    Motion::new(0.18).cubic_bezier(0.2, 0.0, 0.0, 1.0)
}

fn reveal_motion() -> Motion {
    Motion::new(0.18).ease_out()
}

fn pulse_opacity(phase: u8) -> f32 {
    const STEPS: [f32; 6] = [0.42, 0.65, 0.90, 1.0, 0.85, 0.60];
    STEPS[(phase as usize) % STEPS.len()]
}

fn tooltip_label(label: &str, shortcut: Option<&str>) -> String {
    match shortcut {
        Some(key) => format!("{label} ({key})"),
        None => label.to_owned(),
    }
}

// ── Reusable Studio UI Primitives ───────────────────────────────────────────

fn keycap(ui: &mut Ui<'_>, p: Palette, label: &'static str) {
    ui.row()
        .px(6)
        .py(2)
        .min_w(22)
        .center()
        .rounded(5)
        .bg(Color::hex(p.surface))
        .border(1, Color::hex(p.line))
        .shadow(2, 1, Color::hex(p.ink).alpha(0.06))
        .children(|ui| {
            ui.text(label)
                .mono()
                .text_size(11.0)
                .line_height(15)
                .font_semibold()
                .text_color(Color::hex(p.ink_soft));
        });
}

fn shortcut_item(ui: &mut Ui<'_>, p: Palette, key: &'static str, desc: &'static str) {
    ui.row().gap(6).children(|ui| {
        keycap(ui, p, key);
        ui.text(desc)
            .text_size(12.5)
            .font_medium()
            .text_color(Color::hex(p.muted));
    });
}

fn live_dot(ui: &mut Ui<'_>, color: u32, opacity: f32) {
    ui.row()
        .size(7, 7)
        .rounded_full()
        .bg(Color::hex(color).alpha(opacity));
}

fn skeleton_lines(ui: &mut Ui<'_>, p: Palette, pulse_phase: u8) {
    let widths = [0.88f32, 0.74, 0.50];
    ui.column().w_fill().gap(11).pt(6).children(|ui| {
        for (idx, ratio) in widths.into_iter().enumerate() {
            let alpha = 0.50 + 0.45 * pulse_opacity(pulse_phase.wrapping_add(idx as u8));
            ui.row()
                .h(13)
                .w(Sizing::Percent(ratio))
                .rounded(6.5)
                .bg(Color::hex(p.canvas).alpha(alpha));
        }
    });
}

fn empty_state_emblem(ui: &mut Ui<'_>, p: Palette, icon: IconName) {
    ui.row()
        .center()
        .size(54, 54)
        .rounded(16)
        .bg(Color::hex(p.surface))
        .border(1, Color::hex(p.line))
        .shadow(14, 4, Color::hex(p.ink).alpha(0.07))
        .children(|ui| {
            ui.row()
                .center()
                .size(38, 38)
                .rounded(11)
                .bg(Color::hex(p.source_bg))
                .children(|ui| {
                    ui.icon(icon).size(20).text_color(Color::hex(p.ink));
                });
        });
}

fn elevated_white_pill(
    ui: &mut Ui<'_>,
    p: Palette,
    icon: IconName,
    label: &str,
    success: bool,
    key_hint: Option<&'static str>,
    tooltip: Option<&str>,
) -> Response {
    let fg = Color::hex(if success { SUCCESS } else { p.ink });
    let icon_fg = Color::hex(if success { SUCCESS } else { p.ink_soft });
    let bg = Color::hex(if success { SUCCESS_SOFT } else { p.surface });
    let border = Color::hex(if success { SUCCESS_LINE } else { p.line });
    let hover_bg = Color::hex(if success { SUCCESS_SOFT } else { p.source_bg });
    let hover_border = Color::hex(if success { SUCCESS_LINE } else { p.line_strong });
    let (_, resp) = ui
        .row()
        .center()
        .gap(6)
        .h(30)
        .px(11)
        .rounded(8)
        .bg(bg)
        .border(1, border)
        .shadow(4, 1, Color::hex(p.ink).alpha(0.045))
        .hover(|s| s.bg(hover_bg).border(1, hover_border))
        .children_with_response(|ui| {
            ui.icon(icon).size(14).text_color(icon_fg);
            ui.text(label).text_size(12.5).font_medium().text_color(fg);
            if let Some(key) = key_hint {
                keycap(ui, p, key);
            }
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if let Some(tip) = tooltip {
        ui.tooltip(&resp, tip);
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn quiet_action_pill(
    ui: &mut Ui<'_>,
    p: Palette,
    icon: IconName,
    label: Option<&str>,
    active: bool,
    success: bool,
    disabled: bool,
    tooltip: Option<&str>,
) -> Response {
    let fg = Color::hex(if disabled {
        p.faint
    } else if success {
        SUCCESS
    } else if active {
        p.accent
    } else {
        p.ink_soft
    });
    let bg = if success {
        Color::hex(SUCCESS_SOFT)
    } else if active {
        Color::hex(p.accent_soft)
    } else {
        Color::hex(p.surface).alpha(0.0)
    };
    let border = if success {
        Color::hex(SUCCESS_LINE)
    } else if active {
        Color::hex(p.accent_line)
    } else {
        Color::hex(p.line).alpha(0.0)
    };
    let hover_bg = if success {
        Color::hex(SUCCESS_SOFT)
    } else if active {
        Color::hex(p.accent_soft_hover)
    } else {
        Color::hex(p.canvas)
    };
    let container = ui
        .row()
        .center()
        .gap(5)
        .h(28)
        .when(label.is_some(), |r| r.px(9))
        .when(label.is_none(), |r| r.w(28))
        .rounded(7)
        .bg(bg)
        .border(1, border)
        .disabled(disabled)
        .when(!disabled, |r| r.hover(|s| s.bg(hover_bg)));
    let (_, resp) = container.children_with_response(|ui| {
        ui.icon(icon).size(14.5).text_color(fg);
        if let Some(text) = label {
            ui.text(text).text_size(12.5).font_medium().text_color(fg);
        }
    });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if let Some(tip) = tooltip {
        ui.tooltip(&resp, tip);
    }
    resp
}

fn header_icon_btn(
    ui: &mut Ui<'_>,
    p: Palette,
    icon: IconName,
    active: bool,
    danger_hover: bool,
    tooltip: &str,
) -> Response {
    let fg = Color::hex(if active { p.accent } else { p.muted });
    let bg = if active {
        Color::hex(p.accent_soft)
    } else {
        Color::hex(p.chrome).alpha(0.0)
    };
    let border = if active {
        Color::hex(p.accent_line)
    } else {
        Color::hex(p.line).alpha(0.0)
    };
    let hover_bg = if danger_hover {
        Color::hex(DANGER_SOFT)
    } else if active {
        Color::hex(p.accent_soft_hover)
    } else {
        Color::hex(p.canvas)
    };
    let hover_border = if danger_hover {
        Color::hex(DANGER_LINE)
    } else if active {
        Color::hex(p.accent_line)
    } else {
        Color::hex(p.line).alpha(0.0)
    };
    let (_, resp) = ui
        .row()
        .center()
        .size(30, 30)
        .rounded(8)
        .bg(bg)
        .border(1, border)
        .hover(|s| s.bg(hover_bg).border(1, hover_border))
        .children_with_response(|ui| {
            ui.icon(icon).size(15.5).text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tooltip);
    resp
}

fn primary_pill_btn(
    ui: &mut Ui<'_>,
    p: Palette,
    icon: IconName,
    label: &str,
    danger: bool,
    tooltip: Option<&str>,
) -> Response {
    let (_, resp) = if danger {
        let fg = Color::hex(DANGER);
        ui.row()
            .center()
            .gap(6)
            .h(32)
            .px(13)
            .rounded(9)
            .bg(Color::hex(DANGER_SOFT))
            .border(1, Color::hex(DANGER_LINE))
            .hover(|s| s.bg(Color::hex(0xfee2e2)).border(1, Color::hex(0xfca5a5)))
            .active(|s| s.bg(Color::hex(0xfecaca)))
            .children_with_response(|ui| {
                ui.icon(icon).size(13.5).text_color(fg);
                ui.text(label)
                    .text_size(13.0)
                    .font_semibold()
                    .text_color(fg);
            })
    } else {
        let fg = Color::hex(0xffffff);
        ui.row()
            .center()
            .gap(6)
            .h(32)
            .px(14)
            .rounded(9)
            .bg_gradient(Gradient::linear(
                180.0,
                Color::hex(p.primary_top),
                Color::hex(p.primary),
            ))
            .border(1, Color::hex(p.primary))
            .shadow(6, 2, Color::hex(p.ink).alpha(0.14))
            .hover(|s| s.bg(Color::hex(p.primary_hover)))
            .active(|s| s.bg(Color::hex(p.primary_active)))
            .children_with_response(|ui| {
                ui.icon(icon).size(14.5).text_color(fg);
                ui.text(label)
                    .text_size(13.0)
                    .font_semibold()
                    .text_color(fg);
            })
    };
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if let Some(tip) = tooltip {
        ui.tooltip(&resp, tip);
    }
    resp
}

// ── Async Channel Messages & Page State ─────────────────────────────────────

enum UiMessage {
    PageEvents {
        page: usize,
        id: u64,
        events: Vec<Event>,
    },
    HistoryLoaded(anyhow::Result<Vec<HistoryEntry>>),
    CopyFinished {
        tag: String,
        result: anyhow::Result<()>,
    },
    PinFinished {
        pinned: bool,
        result: anyhow::Result<()>,
    },
    CaptureFinished(anyhow::Result<Option<Screenshot>>),
    PreviewDecoded {
        path: PathBuf,
        result: anyhow::Result<Bitmap>,
    },
}

struct RenderEntry {
    body: MarkdownDoc,
    reason: MarkdownDoc,
}

struct Page {
    state: PageState,
    body: MarkdownDoc,
    reason: MarkdownDoc,
    rows: Vec<RenderEntry>,
    pending_scroll_top: bool,
    pending_reply_scroll: Option<usize>,
    job: Option<RequestTask>,
    forward: Option<tokio::task::JoinHandle<()>>,
    reason_expanded: bool,
}

impl Page {
    fn new(model: String) -> Self {
        Self {
            state: PageState::new(model),
            body: MarkdownDoc::default(),
            reason: MarkdownDoc::default(),
            rows: Vec::new(),
            pending_scroll_top: false,
            pending_reply_scroll: None,
            job: None,
            forward: None,
            reason_expanded: false,
        }
    }

    fn cancel(&mut self) {
        self.pending_reply_scroll = None;
        if let Some(job) = self.job.take() {
            job.abort();
        }
        if let Some(forward) = self.forward.take() {
            forward.abort();
        }
        self.state.cancel();
        self.rows.truncate(self.state.entries.len());
    }

    fn clear(&mut self) {
        self.cancel();
        self.state.clear();
        self.rows.clear();
        self.pending_scroll_top = true;
        self.body.clear();
        self.reason.clear();
    }

    fn sync_rows(&mut self) {
        self.rows.truncate(self.state.entries.len());
        for e in self.state.entries.iter().skip(self.rows.len()) {
            let mut body = MarkdownDoc::default();
            body.sync(&e.content);
            let mut reason = MarkdownDoc::default();
            reason.sync(&e.reasoning);
            self.rows.push(RenderEntry { body, reason });
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
        }
        if let Some(forward) = self.forward.take() {
            forward.abort();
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
    previous_focus: Option<InputKind>,
    entries: Option<anyhow::Result<Vec<HistoryEntry>>>,
    selected: Option<usize>,
    reset_detail_scroll: bool,
    load_job: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for HistoryPanel {
    fn drop(&mut self) {
        if let Some(job) = self.load_job.take() {
            job.abort();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputKind {
    Composer,
    SourceEditor,
    MessageEditor,
    ModelInput,
    KeyInput,
    UrlInput,
    TextModelInput,
    VisionModelInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FocusTarget {
    Input(InputKind),
    Clear,
}

pub struct PopTranslate {
    config: Config,
    directory: PathBuf,
    service: Service,
    runtime: tokio::runtime::Handle,
    tx: async_channel::Sender<UiMessage>,
    rx: async_channel::Receiver<UiMessage>,
    waker: Arc<Mutex<Option<Waker>>>,
    initial_bootstrapped: bool,
    initial_request: Option<(Request, RequestTask)>,
    source: String,
    tab: Tab,
    tab_rects: Option<[(f32, f32); 4]>,
    mode_rects: [Option<[(f32, f32); 2]>; 2],
    pages: [Page; 4],
    thinking: bool,
    detailed: bool,
    vision_detailed: bool,
    source_expanded: bool,
    source_overflow: bool,
    editing_source: bool,
    editing_message: Option<(Tab, usize)>,
    show_settings: bool,
    history_panel: Option<HistoryPanel>,
    show_help: bool,
    pinned: bool,
    pending_always_on_top: Option<bool>,
    composer_text: String,
    composer_drafts: [String; 2],
    source_draft: String,
    message_draft: String,
    model_draft: String,
    key_draft: String,
    url_draft: String,
    text_model_draft: String,
    vision_model_draft: String,
    show_key: bool,
    focused_input: Option<InputKind>,
    pending_focus: Option<FocusTarget>,
    screenshot: Option<Screenshot>,
    preview_bitmap: Option<(PathBuf, Bitmap)>,
    preview_loading_path: Option<PathBuf>,
    preview: bool,
    capturing: bool,
    pending_minimize_window: bool,
    pending_focus_window: bool,
    pending_upload: Option<PendingUpload>,
    notice: Option<String>,
    notice_kind: NoticeKind,
    last_notice: Option<(String, NoticeKind)>,
    notice_expires_at: Option<Instant>,
    copied_tag: Option<String>,
    copied_expires_at: Option<Instant>,
    last_activity: Instant,
    pulse_origin: Instant,
    capture_job: Option<tokio::task::JoinHandle<()>>,
    #[cfg(all(test, feature = "ui-tests"))]
    test_rects: std::collections::HashMap<String, Rect>,
    #[cfg(all(test, feature = "ui-tests"))]
    test_scroll_offsets: [f32; 4],
    #[cfg(all(test, feature = "ui-tests"))]
    test_scroll_max: [f32; 4],
    #[cfg(all(test, feature = "ui-tests"))]
    test_scroll_requests: [Option<f32>; 4],
}

impl PopTranslate {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: Config,
        directory: PathBuf,
        service: Service,
        runtime: tokio::runtime::Handle,
        source: String,
        tab: Tab,
        screenshot: Option<Screenshot>,
        initial_request: Option<(Request, RequestTask)>,
    ) -> Self {
        let pages = std::array::from_fn(|i| {
            Page::new(if i == 3 {
                config.vision_model.clone()
            } else {
                config.model.clone()
            })
        });
        let (tx, rx) = async_channel::unbounded();
        let model_draft = if tab == Tab::Vision {
            config.vision_model.clone()
        } else {
            config.model.clone()
        };
        let show_settings = !config.has_api_key();
        let key_draft = config.api_key.clone();
        let url_draft = config.api_url.clone();
        let text_model_draft = config.model.clone();
        let vision_model_draft = config.vision_model.clone();
        let source_draft = source.clone();
        let now = Instant::now();
        let mut this = Self {
            config,
            directory,
            service,
            runtime,
            tx,
            rx,
            waker: Arc::new(Mutex::new(None)),
            initial_bootstrapped: false,
            initial_request,
            source,
            tab,
            tab_rects: None,
            mode_rects: [None, None],
            pages,
            thinking: false,
            detailed: false,
            vision_detailed: false,
            source_expanded: false,
            source_overflow: false,
            editing_source: false,
            editing_message: None,
            show_settings,
            history_panel: None,
            show_help: false,
            pinned: false,
            pending_always_on_top: None,
            composer_text: String::new(),
            composer_drafts: Default::default(),
            source_draft,
            message_draft: String::new(),
            model_draft,
            key_draft,
            url_draft,
            text_model_draft,
            vision_model_draft,
            show_key: false,
            focused_input: None,
            pending_focus: if show_settings {
                Some(FocusTarget::Input(InputKind::KeyInput))
            } else if matches!(tab, Tab::Chat | Tab::Vision) {
                Some(FocusTarget::Input(InputKind::Composer))
            } else {
                None
            },
            screenshot: None,
            preview_bitmap: None,
            preview_loading_path: None,
            preview: false,
            capturing: false,
            pending_minimize_window: false,
            pending_focus_window: false,
            pending_upload: None,
            notice: None,
            notice_kind: NoticeKind::Info,
            last_notice: None,
            notice_expires_at: None,
            copied_tag: None,
            copied_expires_at: None,
            last_activity: now,
            pulse_origin: now,
            capture_job: None,
            #[cfg(all(test, feature = "ui-tests"))]
            test_rects: std::collections::HashMap::new(),
            #[cfg(all(test, feature = "ui-tests"))]
            test_scroll_offsets: [0.0; 4],
            #[cfg(all(test, feature = "ui-tests"))]
            test_scroll_max: [0.0; 4],
            #[cfg(all(test, feature = "ui-tests"))]
            test_scroll_requests: [None; 4],
        };
        this.set_screenshot(screenshot);
        this
    }

    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    fn palette(&self) -> Palette {
        WHITE_PALETTE
    }

    fn pulse_phase(&self) -> u8 {
        ((self.pulse_origin.elapsed().as_millis() / 180) % 6) as u8
    }

    fn any_input_focused(&self) -> bool {
        self.focused_input.is_some() || matches!(self.pending_focus, Some(FocusTarget::Input(_)))
    }

    fn request_focus(&mut self, target: FocusTarget) {
        self.pending_focus = Some(target);
        match target {
            FocusTarget::Input(kind) => self.focused_input = Some(kind),
            FocusTarget::Clear => self.focused_input = None,
        }
    }

    fn focus_page(&mut self) {
        if matches!(self.tab, Tab::Chat | Tab::Vision) {
            self.request_focus(FocusTarget::Input(InputKind::Composer));
        } else {
            self.request_focus(FocusTarget::Clear);
        }
    }

    fn show_notice(
        &mut self,
        message: impl Into<String>,
        kind: NoticeKind,
        auto_dismiss: Option<Duration>,
    ) {
        let text = message.into();
        self.notice_kind = kind;
        self.last_notice = Some((text.clone(), kind));
        self.notice = Some(text);
        self.notice_expires_at = auto_dismiss.map(|d| Instant::now() + d);
    }

    fn clear_notice(&mut self) {
        self.notice = None;
        self.notice_expires_at = None;
    }

    fn mark_copied(&mut self, tag: impl Into<String>) {
        self.copied_tag = Some(tag.into());
        self.copied_expires_at = Some(Instant::now() + Duration::from_millis(1600));
    }

    fn is_copied(&self, tag: &str) -> bool {
        self.copied_tag.as_deref() == Some(tag)
    }

    fn toggle_history(&mut self) {
        self.touch();
        if self.history_panel.is_some() {
            self.close_history();
            return;
        }

        let history = self.service.history.clone();
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        let load_job = self.runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                history
                    .ok_or_else(|| anyhow::anyhow!("历史记录数据库不可用"))?
                    .recent()
            })
            .await
            .unwrap_or_else(|e| Err(anyhow::anyhow!("读取历史记录失败: {e}")));
            let _ = tx.send(UiMessage::HistoryLoaded(result)).await;
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
        self.history_panel = Some(HistoryPanel {
            previous_focus: self.focused_input,
            entries: None,
            selected: None,
            reset_detail_scroll: false,
            load_job: Some(load_job),
        });
        self.show_help = false;
        self.request_focus(FocusTarget::Clear);
    }

    fn close_history(&mut self) {
        if let Some(panel) = self.history_panel.take() {
            match panel.previous_focus {
                Some(kind) => self.request_focus(FocusTarget::Input(kind)),
                None => self.request_focus(FocusTarget::Clear),
            }
        }
    }

    fn history_back(&mut self) {
        if let Some(panel) = &mut self.history_panel
            && panel.selected.take().is_some()
        {
            return;
        }
        self.close_history();
    }

    fn switch_tab(&mut self, tab: Tab) {
        self.close_history();
        if self.show_settings && self.config.has_api_key() {
            self.show_settings = false;
            if self.tab == tab {
                self.focus_page();
                return;
            }
        }
        if self.tab == tab {
            return;
        }
        self.touch();
        self.commit_model();
        let old_page = index(self.tab);
        if old_page >= 2 {
            self.composer_drafts[old_page - 2] = self.composer_text.clone();
        }
        if index(tab) >= 2 {
            self.composer_text = self.composer_drafts[index(tab) - 2].clone();
        }
        if self.editing_source {
            let draft = self.source_draft.trim().to_owned();
            if !draft.is_empty() && draft != self.source {
                self.source = draft;
                for page in &mut self.pages[..3] {
                    page.clear();
                }
            }
        }
        self.tab = tab;
        self.editing_source = false;
        self.editing_message = None;
        self.clear_notice();
        self.model_draft = self.pages[index(tab)].state.model.clone();
        self.focus_page();
        self.ensure_result();
    }

    fn ensure_result(&mut self) {
        if matches!(self.tab, Tab::Translate | Tab::Explain) && !self.source.is_empty() {
            let p = &self.pages[index(self.tab)].state;
            if !p.loading && p.result.is_empty() && p.error.is_none() {
                self.start_current(false);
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

    fn start_current(&mut self, regenerate: bool) {
        if !self.config.has_api_key() {
            self.show_settings = true;
            self.request_focus(FocusTarget::Input(InputKind::KeyInput));
            return;
        }
        if matches!(self.tab, Tab::Translate | Tab::Explain) {
            if self.source.trim().is_empty() {
                return;
            }
            let mut r = self.request(self.tab);
            r.use_cache = !regenerate;
            self.start_request(r);
        } else if self.tab == Tab::Vision && self.pages[3].state.last_user().is_none() {
            self.analyze_vision();
        } else {
            self.regenerate();
        }
    }

    fn start_request(&mut self, r: Request) {
        self.start_request_with_task(r, None);
    }

    fn start_request_with_task(&mut self, r: Request, task: Option<RequestTask>) {
        self.submit_request(r, RequestAction::None, task);
    }

    fn submit_request(
        &mut self,
        request: Request,
        action: RequestAction,
        task: Option<RequestTask>,
    ) -> bool {
        if self.pending_upload.is_some() {
            return false;
        }
        self.touch();
        let characters = match request.upload_text_chars() {
            Ok(characters) => characters,
            Err(error) => {
                self.show_notice(error.to_string(), NoticeKind::Error, None);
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
            return false;
        }
        self.launch_request(request, action, task);
        true
    }

    fn confirm_upload(&mut self) {
        let Some(pending) = self.pending_upload.take() else {
            return;
        };
        if matches!(pending.action, RequestAction::Send) {
            self.composer_text.clear();
        }
        self.launch_request(pending.request, pending.action, None);
        self.focus_page();
    }

    fn cancel_upload(&mut self) {
        self.pending_upload = None;
        self.touch();
        if self.editing_message.is_some() {
            self.request_focus(FocusTarget::Input(InputKind::MessageEditor));
        } else {
            self.focus_page();
        }
    }

    fn launch_request(&mut self, r: Request, action: RequestAction, task: Option<RequestTask>) {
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
            self.pages[i].body.clear();
        }
        self.pages[i].reason.clear();
        self.pages[i].sync_rows();
        if conversation {
            // Locate the new reply once after layout, even if a fast/cached
            // response arrives before the first frame. Never follow its end.
            self.pages[i].pending_reply_scroll = self.pages[i].rows.len().checked_sub(1);
        } else {
            self.pages[i].pending_scroll_top = true;
        }
        let task =
            task.unwrap_or_else(|| self.service.start(self.config.clone(), r, &self.runtime));
        let rx = task.events();
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        self.pages[i].job = Some(task);
        self.pages[i].forward = Some(self.runtime.spawn(async move {
            while let Ok(first) = rx.recv().await {
                let (batch, terminal) = coalesce_events(first, &rx);
                if tx
                    .send(UiMessage::PageEvents {
                        page: i,
                        id,
                        events: batch,
                    })
                    .await
                    .is_err()
                {
                    break;
                }
                if let Ok(guard) = waker.lock()
                    && let Some(w) = guard.as_ref()
                {
                    w.wake();
                }
                if terminal {
                    break;
                }
            }
        }));
    }

    #[cfg(all(test, feature = "ui-tests"))]
    fn on_event(&mut self, i: usize, id: u64, event: Event) {
        self.on_events(i, id, vec![event]);
    }

    fn on_events(&mut self, i: usize, id: u64, events: Vec<Event>) {
        let p = &mut self.pages[i];
        let mut applied = false;
        let mut body_dirty = false;
        let mut reason_dirty = false;
        for event in events {
            if !p.state.apply(id, &event) {
                continue;
            }
            applied = true;
            match &event {
                Event::Delta(_) => body_dirty = true,
                Event::Reasoning(_) => {
                    reason_dirty = true;
                    p.reason_expanded = true;
                }
                Event::Done | Event::Error(_) => {
                    p.reason_expanded = false;
                    p.rows.truncate(p.state.entries.len());
                    if p.pending_reply_scroll.is_some_and(|n| n >= p.rows.len()) {
                        p.pending_reply_scroll = None;
                    }
                    p.job = None;
                    p.forward = None;
                }
                _ => {}
            }
        }
        if !applied {
            return;
        }
        if body_dirty {
            // Translate renders plain selectable text directly from state.result;
            // skip Markdown parsing on tab 0.
            if i != 0 {
                p.body.sync(&p.state.result);
            }
            if let (Some(entry), Some(row)) = (p.state.entries.last(), p.rows.last_mut()) {
                row.body.sync(&entry.content);
            }
        }
        if reason_dirty {
            p.reason.sync(&p.state.reasoning);
            if let (Some(entry), Some(row)) = (p.state.entries.last(), p.rows.last_mut()) {
                row.reason.sync(&entry.reasoning);
            }
        }
    }

    fn send(&mut self) {
        self.commit_model();
        if !matches!(self.tab, Tab::Chat | Tab::Vision) {
            return;
        }
        let input = self.composer_text.trim().to_string();
        if input.is_empty() {
            return;
        }
        if self.tab == Tab::Vision && self.screenshot.is_none() {
            self.show_notice(
                "请先截图，再围绕截图提问",
                NoticeKind::Info,
                Some(Duration::from_millis(2600)),
            );
            return;
        }
        let i = index(self.tab);
        let mut r = self.request(self.tab);
        r.input = input;
        r.history = self.pages[i].state.history();
        if self.submit_request(r, RequestAction::Send, None) {
            self.composer_text.clear();
        }
    }

    fn regenerate(&mut self) {
        let i = index(self.tab);
        if i < 2 {
            self.start_current(true);
            return;
        }
        if let Some(u) = self.pages[i].state.last_user() {
            if let Some((history, input)) = self.pages[i].state.replay_request(u, None) {
                let mut r = self.request(self.tab);
                r.history = history;
                r.input = input;
                self.submit_request(r, RequestAction::Replay(u), None);
            }
        } else if self.tab == Tab::Vision {
            self.analyze_vision();
        }
    }

    fn stop(&mut self) {
        self.pages[index(self.tab)].cancel();
        self.touch();
    }

    fn edit_source(&mut self) {
        self.source_draft = self.source.clone();
        self.editing_source = true;
        self.request_focus(FocusTarget::Input(InputKind::SourceEditor));
        self.touch();
    }

    fn apply_source(&mut self) {
        let s = self.source_draft.trim().to_owned();
        if s.is_empty() {
            self.show_notice(
                "请输入原文",
                NoticeKind::Error,
                Some(Duration::from_millis(2800)),
            );
            return;
        }
        self.source = s;
        for p in &mut self.pages[..3] {
            p.clear();
        }
        self.editing_source = false;
        self.request_focus(FocusTarget::Clear);
        self.start_current(false);
    }

    fn edit_message(&mut self, i: usize) {
        self.message_draft = self.pages[index(self.tab)].state.entries[i].content.clone();
        self.editing_message = Some((self.tab, i));
        self.request_focus(FocusTarget::Input(InputKind::MessageEditor));
    }

    fn apply_message(&mut self) {
        let Some((tab, n)) = self.editing_message else {
            return;
        };
        let text = self.message_draft.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let i = index(tab);
        if let Some((history, input)) = self.pages[i].state.replay_request(n, Some(&text)) {
            let mut r = self.request(tab);
            r.history = history;
            r.input = input;
            if self.submit_request(r, RequestAction::Replay(n), None) {
                self.request_focus(FocusTarget::Clear);
            }
        }
    }

    fn clear_context(&mut self) {
        // A fresh chat must not regain source, translation, explanation or vision context.
        for p in &mut self.pages {
            p.clear();
        }
        self.pages[2].state.include_context = false;
        self.pages[3].state.include_context = false;
        self.editing_message = None;
        self.touch();
        self.show_notice(
            "已清空全部对话与上下文",
            NoticeKind::Info,
            Some(Duration::from_millis(2200)),
        );
    }

    fn commit_model(&mut self) {
        let value = self.model_draft.trim().to_owned();
        let i = index(self.tab);
        if value.is_empty() {
            self.model_draft = self.pages[i].state.model.clone();
        } else if self.pages[i].state.model != value {
            self.pages[i].cancel();
            self.pages[i].state.model = value;
        }
    }

    fn toggle_thinking(&mut self) {
        self.thinking = !self.thinking;
        self.touch();
        let i = index(self.tab);
        if self.pages[i].state.loading {
            self.pages[i].cancel();
            if i < 2 {
                self.start_current(true);
            }
        }
    }

    fn copy(&mut self, text: String, tag: impl Into<String>) {
        self.touch();
        let tag = tag.into();
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        self.runtime.spawn(async move {
            let result = desktop::copy_text(&text).await;
            let _ = tx.send(UiMessage::CopyFinished { tag, result }).await;
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
    }

    fn open_url(&self, url: String) {
        self.runtime.spawn(async move {
            let _ = desktop::open_url(&url).await;
        });
    }

    fn search(&self) {
        let url = desktop::search_url(&self.source);
        self.open_url(url);
    }

    fn pin(&mut self) {
        self.pinned = !self.pinned;
        self.pending_always_on_top = Some(self.pinned);
        self.touch();
        let pinned = self.pinned;
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        self.runtime.spawn(async move {
            let result = desktop::kde_keep_above(pinned).await;
            let _ = tx.send(UiMessage::PinFinished { pinned, result }).await;
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
    }

    fn analyze_vision(&mut self) {
        if self.screenshot.is_none() {
            return;
        }
        self.pages[3].clear();
        let mut r = self.request(Tab::Vision);
        r.first_vision = true;
        self.start_request(r);
    }

    fn capture(&mut self) {
        if self.capturing {
            return;
        }
        self.pages[3].cancel();
        self.capturing = true;
        self.pending_minimize_window = true;
        self.touch();
        self.show_notice("请框选截图区域，Esc 取消", NoticeKind::Info, None);
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        self.capture_job = Some(self.runtime.spawn(async move {
            let result = desktop::capture_screenshot().await;
            let _ = tx.send(UiMessage::CaptureFinished(result)).await;
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        }));
    }

    fn save_settings(&mut self) {
        let config = Config {
            api_key: self.key_draft.trim().into(),
            api_url: self.url_draft.trim().into(),
            model: self.text_model_draft.trim().into(),
            vision_model: self.vision_model_draft.trim().into(),
            timeout: self.config.timeout,
            theme: self.config.theme.clone(),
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
                self.model_draft = self.pages[index(self.tab)].state.model.clone();
                self.focus_page();
                if self.tab == Tab::Vision
                    && self.screenshot.is_some()
                    && self.pages[3].state.entries.is_empty()
                {
                    self.analyze_vision();
                } else {
                    self.ensure_result();
                }
                self.show_notice(
                    "配置已保存",
                    NoticeKind::Success,
                    Some(Duration::from_millis(2200)),
                );
            }
            Err(e) => self.show_notice(
                e.to_string(),
                NoticeKind::Error,
                Some(Duration::from_millis(4200)),
            ),
        }
        self.touch();
    }

    fn set_screenshot(&mut self, shot: Option<Screenshot>) {
        self.preview_bitmap = None;
        self.preview_loading_path = None;
        self.screenshot = shot;
        if let Some(shot) = &self.screenshot {
            let path = shot.path.clone();
            self.preview_loading_path = Some(path.clone());
            let tx = self.tx.clone();
            let waker = self.waker.clone();
            self.runtime.spawn(async move {
                let decode_path = path.clone();
                let result = tokio::task::spawn_blocking(move || {
                    screenshot_preview::decode_bitmap(&decode_path)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!("预览解码失败: {e}")));
                let _ = tx.send(UiMessage::PreviewDecoded { path, result }).await;
                if let Ok(guard) = waker.lock()
                    && let Some(w) = guard.as_ref()
                {
                    w.wake();
                }
            });
        }
    }

    fn ensure_preview_loaded(&mut self) {
        let Some(shot) = &self.screenshot else {
            return;
        };
        if self
            .preview_bitmap
            .as_ref()
            .is_some_and(|(p, _)| *p == shot.path)
        {
            return;
        }
        if self.preview_loading_path.as_ref() == Some(&shot.path) {
            return;
        }
        let path = shot.path.clone();
        self.preview_loading_path = Some(path.clone());
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        self.runtime.spawn(async move {
            let decode_path = path.clone();
            let result = tokio::task::spawn_blocking(move || {
                screenshot_preview::decode_bitmap(&decode_path)
            })
            .await
            .unwrap_or_else(|e| Err(anyhow::anyhow!("预览解码失败: {e}")));
            let _ = tx.send(UiMessage::PreviewDecoded { path, result }).await;
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        });
    }

    fn preview_bitmap(&self) -> Option<&Bitmap> {
        let shot = self.screenshot.as_ref()?;
        self.preview_bitmap
            .as_ref()
            .filter(|(path, _)| *path == shot.path)
            .map(|(_, bitmap)| bitmap)
    }

    fn drain_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                UiMessage::PageEvents { page, id, events } => {
                    self.on_events(page, id, events);
                }
                UiMessage::HistoryLoaded(entries) => {
                    if let Some(panel) = &mut self.history_panel {
                        panel.entries = Some(entries);
                        panel.load_job = None;
                    }
                }
                UiMessage::CopyFinished { tag, result } => match result {
                    Ok(()) => {
                        self.mark_copied(tag);
                        self.show_notice(
                            "已复制到剪贴板",
                            NoticeKind::Success,
                            Some(Duration::from_millis(2000)),
                        );
                    }
                    Err(e) => {
                        self.show_notice(
                            e.to_string(),
                            NoticeKind::Error,
                            Some(Duration::from_millis(2000)),
                        );
                    }
                },
                UiMessage::PinFinished { pinned, result } => {
                    let message = if result.is_ok() {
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
                    self.show_notice(message, NoticeKind::Info, Some(Duration::from_millis(2400)));
                }
                UiMessage::CaptureFinished(result) => {
                    self.pending_focus_window = true;
                    self.capturing = false;
                    self.capture_job = None;
                    match result {
                        Ok(Some(shot)) => {
                            self.set_screenshot(Some(shot));
                            self.preview = false;
                            self.pages[3].state.include_context = true;
                            self.clear_notice();
                            self.analyze_vision();
                        }
                        Ok(None) => self.show_notice(
                            "已取消截图",
                            NoticeKind::Info,
                            Some(Duration::from_millis(2000)),
                        ),
                        Err(e) => self.show_notice(
                            e.to_string(),
                            NoticeKind::Error,
                            Some(Duration::from_millis(4000)),
                        ),
                    }
                }
                UiMessage::PreviewDecoded { path, result } => {
                    if self.screenshot.as_ref().is_some_and(|s| s.path == path) {
                        self.preview_loading_path = None;
                        if let Ok(bitmap) = result {
                            self.preview_bitmap = Some((path, bitmap));
                        }
                    }
                }
            }
        }
    }

    fn process_timers(&mut self, ui: &mut Ui<'_>) {
        let now = Instant::now();
        if self.notice_expires_at.is_some_and(|at| now >= at) {
            self.notice = None;
            self.notice_expires_at = None;
        }
        if self.copied_expires_at.is_some_and(|at| now >= at) {
            self.copied_tag = None;
            self.copied_expires_at = None;
        }
        let active_i = index(self.tab);
        let active = &self.pages[active_i].state;
        let waiting_first_token = active.loading
            && if active_i < 2 {
                active.result.is_empty()
            } else {
                active
                    .entries
                    .last()
                    .is_none_or(|e| e.role != "assistant" || e.content.is_empty())
            };
        let busy = self.pages.iter().any(|p| p.state.loading) || self.capturing;
        if !self.pinned && !busy && self.last_activity.elapsed() > Duration::from_secs(180) {
            ui.quit();
            return;
        }

        let mut next_wake: Option<Duration> = None;
        let mut schedule = |d: Duration| {
            next_wake = Some(next_wake.map_or(d, |cur| cur.min(d)));
        };
        if let Some(at) = self.notice_expires_at {
            schedule(at.saturating_duration_since(now));
        }
        if let Some(at) = self.copied_expires_at {
            schedule(at.saturating_duration_since(now));
        }
        if waiting_first_token {
            schedule(Duration::from_millis(180));
        } else if busy {
            schedule(Duration::from_secs(1));
        } else if !self.pinned {
            let remaining = Duration::from_secs(180).saturating_sub(self.last_activity.elapsed());
            schedule(remaining.max(Duration::from_secs(1)));
        }
        if let Some(delay) = next_wake {
            ui.request_repaint_after(delay);
        }
    }

    fn bootstrap_if_needed(&mut self) {
        if self.initial_bootstrapped {
            return;
        }
        self.initial_bootstrapped = true;
        if !self.show_settings {
            self.focus_page();
            if let Some((request, task)) = self.initial_request.take() {
                self.start_request_with_task(request, Some(task));
            } else if self.tab == Tab::Vision && self.screenshot.is_some() {
                self.analyze_vision();
            } else {
                self.ensure_result();
            }
        }
    }

    #[cfg(all(test, feature = "ui-tests"))]
    fn record_rect(&mut self, key: impl Into<String>, rect: Rect) {
        self.test_rects.insert(key.into(), rect);
    }

    #[cfg(not(all(test, feature = "ui-tests")))]
    fn record_rect(&mut self, _key: &str, _rect: Rect) {}

    fn sync_focus(&mut self, ui: &mut Ui<'_>, kind: InputKind, resp: &Response) {
        if self.pending_focus == Some(FocusTarget::Input(kind)) {
            ui.focus(resp);
            self.pending_focus = None;
            self.focused_input = Some(kind);
            return;
        }
        if resp.focused() {
            self.focused_input = Some(kind);
        } else if self.focused_input == Some(kind) {
            self.focused_input = None;
        }
    }

    fn handle_markdown_action(&mut self, action: Option<MarkdownAction>) {
        match action {
            Some(MarkdownAction::OpenUrl(url)) => self.open_url(url),
            Some(MarkdownAction::CopyCode(code)) => self.copy(code, "code-block"),
            None => {}
        }
    }
}

impl Drop for PopTranslate {
    fn drop(&mut self) {
        if let Some(job) = self.capture_job.take() {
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

fn has_plain_enter(ui: &Ui<'_>) -> bool {
    let input = ui.input();
    if !input.preedit.is_empty() || input.shift || input.command {
        return false;
    }
    if input.shortcuts.iter().any(|s| {
        s.key == cpui::KeyCode::Named(Key::Enter)
            && (s.mods.shift || s.mods.ctrl || s.mods.cmd || s.mods.alt)
    }) {
        return false;
    }
    input.keys.contains(&Key::Enter)
}

fn has_command_enter(ui: &Ui<'_>) -> bool {
    let input = ui.input();
    if !input.preedit.is_empty() {
        return false;
    }
    (input.command && input.keys.contains(&Key::Enter))
        || input.shortcuts.contains(&Shortcut::command(Key::Enter))
}

// ── View Rendering ──────────────────────────────────────────────────────────

impl PopTranslate {
    fn render_header(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let (win_w, _) = ui.window_size();
        let narrow = win_w < 600.0;
        let show_history = self.history_panel.is_some();
        let active_ix = index(self.tab);

        let pill = self.tab_rects.and_then(|rects| {
            let total_w = (rects[3].0 + rects[3].1).max(1.0);
            let (target_left, target_width) = rects[active_ix];
            let norm_left =
                ui.animate_with("header-tab-left", target_left / total_w, pill_motion());
            let norm_w = ui.animate_with("header-tab-width", target_width / total_w, pill_motion());
            let w = norm_w * total_w;
            (w > 0.5).then_some((norm_left * total_w, w))
        });
        let has_rects = pill.is_some();

        let mut clicked_tab = None;
        let mut clicked_pin = false;
        let mut clicked_history = false;
        let mut clicked_settings = false;
        let mut clicked_help = false;
        let mut clicked_close = false;
        let mut measured_tabs = [Rect::new(0.0, 0.0, 0.0, 0.0); 4];

        ui.row()
            .w_fill()
            .h(52)
            .px(if narrow { 8 } else { 14 })
            .gap(if narrow { 6 } else { 10 })
            .bg(Color::hex(p.chrome))
            .drag_window()
            .children(|ui| {
                // Machined obsidian brand emblem & drag anchor
                let (_, drag_resp) = ui
                    .row()
                    .center()
                    .size(30, 30)
                    .rounded(9)
                    .bg_gradient(Gradient::linear(
                        180.0,
                        Color::hex(p.primary_top),
                        Color::hex(p.primary),
                    ))
                    .shadow(6, 2, Color::hex(p.ink).alpha(0.14))
                    .drag_window()
                    .children_with_response(|ui| {
                        ui.icon(IconName::Sparkle)
                            .size(15)
                            .text_color(Color::hex(0xffffff));
                    });
                if drag_resp.hovered() {
                    ui.set_cursor(CursorIcon::Move);
                }
                ui.tooltip(&drag_resp, "拖动窗口");

                // Recessed porcelain tab track with elevated floating white pill
                ui.row()
                    .p(3)
                    .rounded(11)
                    .bg(Color::hex(p.canvas))
                    .when(self.show_settings || show_history, |r| r.opacity(0.62))
                    .children(|ui| {
                        ui.row().gap(2).children(|ui| {
                            ui.key("header-tab-pill", |ui| {
                                if !self.show_settings
                                    && !show_history
                                    && let Some((pill_left, pill_width)) = pill
                                {
                                    ui.row()
                                        .absolute()
                                        .top(0)
                                        .bottom(0)
                                        .left(pill_left)
                                        .w(pill_width)
                                        .rounded(8)
                                        .bg(Color::hex(p.surface))
                                        .border(1, Color::hex(p.ink).alpha(0.06))
                                        .shadow(6, 1.5, Color::hex(p.ink).alpha(0.08));
                                }
                            });
                            for (n, tab) in TABS.into_iter().enumerate() {
                                let resp = ui.key(("header-tab", n), |ui| {
                                    let active =
                                        !self.show_settings && !show_history && self.tab == tab;
                                    let bg_busy = !active && self.pages[n].state.loading;
                                    let text_fg = Color::hex(if active { p.ink } else { p.muted });
                                    let icon_fg =
                                        Color::hex(if active { p.accent } else { p.muted });
                                    let item = ui
                                        .row()
                                        .center()
                                        .gap(5.5)
                                        .h(30)
                                        .px(if narrow { 7 } else { 12 })
                                        .rounded(8)
                                        .when(active && !has_rects && !show_history, |r| {
                                            r.bg(Color::hex(p.surface))
                                                .border(1, Color::hex(p.ink).alpha(0.06))
                                                .shadow(6, 1.5, Color::hex(p.ink).alpha(0.08))
                                        })
                                        .when(!active, |r| {
                                            r.hover(|s| s.bg(Color::hex(p.ink).alpha(0.045)))
                                        });
                                    let (_, resp) = item.children_with_response(|ui| {
                                        if !narrow {
                                            ui.icon(tab_icon(tab)).size(14).text_color(icon_fg);
                                        }
                                        ui.text(tab.label())
                                            .text_size(12.5)
                                            .font_weight(if active {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .text_color(text_fg);
                                        if bg_busy {
                                            ui.row()
                                                .absolute()
                                                .top(4)
                                                .right(4)
                                                .size(5, 5)
                                                .rounded_full()
                                                .bg(Color::hex(p.accent));
                                        }
                                    });
                                    if resp.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    ui.tooltip(
                                        &resp,
                                        tooltip_label(tab.label(), Some(tab_shortcut(tab))),
                                    );
                                    resp
                                });
                                measured_tabs[n] = resp.rect();
                                #[cfg(all(test, feature = "ui-tests"))]
                                self.record_rect(format!("tab-{n}"), resp.rect());
                                if resp.clicked() {
                                    clicked_tab = Some(tab);
                                }
                            }
                        });
                    });

                ui.spacer();

                // Streamlined utility icons
                ui.row().gap(2).children(|ui| {
                    let pin_tip = tooltip_label(
                        if self.pinned {
                            "取消固定"
                        } else {
                            "固定窗口"
                        },
                        Some("P"),
                    );
                    let pin_resp =
                        header_icon_btn(ui, p, IconName::Pin, self.pinned, false, &pin_tip);
                    self.record_rect("pin", pin_resp.rect());
                    if pin_resp.clicked() {
                        clicked_pin = true;
                    }

                    let hist_resp =
                        header_icon_btn(ui, p, IconName::History, show_history, false, "历史记录");
                    self.record_rect("history", hist_resp.rect());
                    if hist_resp.clicked() {
                        clicked_history = true;
                    }

                    let set_resp = header_icon_btn(
                        ui,
                        p,
                        IconName::Settings,
                        self.show_settings && !show_history,
                        false,
                        "设置",
                    );
                    self.record_rect("settings", set_resp.rect());
                    if set_resp.clicked() {
                        clicked_settings = true;
                    }

                    let help_resp =
                        header_icon_btn(ui, p, IconName::Keyboard, self.show_help, false, "快捷键");
                    self.record_rect("help", help_resp.rect());
                    if help_resp.clicked() {
                        clicked_help = true;
                    }

                    ui.row().w(1).h(14).mx(4).bg(Color::hex(p.line));

                    let close_tip = tooltip_label("关闭", Some("Esc"));
                    let close_resp =
                        header_icon_btn(ui, p, IconName::Close, false, true, &close_tip);
                    self.record_rect("close", close_resp.rect());
                    if close_resp.clicked() {
                        clicked_close = true;
                    }
                });
            });
        // Hairline header separator
        ui.row().w_fill().h(1).bg(Color::hex(p.line_soft));

        // Record measured tab rects for smooth sliding pill indicator
        if measured_tabs.iter().all(|r| r.w > 0.5) {
            let origin = measured_tabs[0].x;
            let measured = [
                (measured_tabs[0].x - origin, measured_tabs[0].w),
                (measured_tabs[1].x - origin, measured_tabs[1].w),
                (measured_tabs[2].x - origin, measured_tabs[2].w),
                (measured_tabs[3].x - origin, measured_tabs[3].w),
            ];
            let changed = match self.tab_rects {
                None => true,
                Some(prev) => prev
                    .iter()
                    .zip(measured.iter())
                    .any(|((pl, pw), (ml, mw))| (pl - ml).abs() > 0.5 || (pw - mw).abs() > 0.5),
            };
            if changed {
                self.tab_rects = Some(measured);
            }
        }

        if let Some(tab) = clicked_tab {
            self.switch_tab(tab);
        }
        if clicked_pin {
            self.pin();
        }
        if clicked_history {
            self.toggle_history();
        }
        if clicked_settings {
            let was_browsing = self.history_panel.is_some();
            self.close_history();
            self.show_settings = was_browsing || !self.show_settings;
            if self.show_settings {
                self.request_focus(FocusTarget::Input(InputKind::KeyInput));
            } else {
                self.focus_page();
            }
            self.touch();
        }
        if clicked_help {
            self.close_history();
            self.show_help = !self.show_help;
            self.touch();
        }
        if clicked_close {
            ui.quit();
        }
    }

    fn render_help_drawer(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let prog = ui.animate_with(
            "help-drawer",
            if self.show_help { 1.0 } else { 0.0 },
            reveal_motion(),
        );
        if prog <= 0.01 {
            return;
        }
        ui.column()
            .w_fill()
            .bg(Color::hex(p.source_bg))
            .opacity(prog)
            .children(|ui| {
                ui.column().w_fill().px(18).py(12).gap(10).children(|ui| {
                    ui.flow().w_fill().gap_x(14).gap_y(8).children(|ui| {
                        shortcut_item(ui, p, "S", "翻译");
                        shortcut_item(ui, p, "W", "解释");
                        shortcut_item(ui, p, "C", "对话");
                        shortcut_item(ui, p, "V", "识图");
                        shortcut_item(ui, p, "E", "编辑");
                        shortcut_item(ui, p, "R", "重生成");
                        shortcut_item(ui, p, "Y", "复制");
                        shortcut_item(ui, p, "F", "搜索");
                        shortcut_item(ui, p, "T", "思考");
                        shortcut_item(ui, p, "X", "上下文");
                        shortcut_item(ui, p, "P", "固定");
                        shortcut_item(ui, p, "Esc", "停止/关闭");
                    });
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.icon(IconName::Info)
                            .size(13.5)
                            .text_color(Color::hex(p.faint));
                        ui.text(
                            "输入框聚焦时自动暂停单键快捷键 · Ctrl+Enter 应用编辑 · 3 分钟无操作自动关闭",
                        )
                        .text_size(12.0)
                        .font_medium()
                        .text_color(Color::hex(p.muted));
                    });
                });
                ui.row().w_fill().h(1).bg(Color::hex(p.line_soft));
            });
    }

    fn render_notice_overlay(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let prog = ui.animate_with(
            "notice-toast",
            if self.notice.is_some() { 1.0 } else { 0.0 },
            reveal_motion(),
        );
        if prog <= 0.01 {
            return;
        }
        let displayed = self
            .notice
            .as_ref()
            .map(|text| (text.clone(), self.notice_kind))
            .or_else(|| self.last_notice.clone());
        let Some((text, kind)) = displayed else {
            return;
        };
        let (bg_col, border_col, fg_col, icon_col, icon) = match kind {
            NoticeKind::Success => (p.surface, SUCCESS_LINE, p.ink, SUCCESS, IconName::Check),
            NoticeKind::Error => (DANGER_SOFT, DANGER_LINE, DANGER, DANGER, IconName::Alert),
            NoticeKind::Info => (p.surface, p.line, p.ink, p.accent, IconName::Info),
        };
        let (win_w, _) = ui.window_size();
        let y = 60.0 - 8.0 * (1.0 - prog);
        let mut dismiss = false;
        ui.overlay(Place::At(0.0, y))
            .w(win_w)
            .items_center()
            .px(16)
            .children(|ui| {
                let (_, pill_resp) = ui
                    .row()
                    .max_w(480)
                    .px(14)
                    .py(8)
                    .gap(8)
                    .rounded_full()
                    .bg(Color::hex(bg_col))
                    .border(1, Color::hex(border_col))
                    .shadow(16, 5, Color::hex(p.ink).alpha(0.11 * prog))
                    .opacity(prog)
                    .children_with_response(|ui| {
                        ui.icon(icon).size(14.5).text_color(Color::hex(icon_col));
                        ui.text(&text)
                            .text_size(13.0)
                            .font_semibold()
                            .text_color(Color::hex(fg_col));
                    });
                if pill_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if pill_resp.clicked() {
                    dismiss = true;
                }
            });
        if dismiss {
            self.clear_notice();
        }
    }

    fn render_upload_confirmation(&mut self, ui: &mut Ui<'_>) {
        let Some(characters) = self.pending_upload.as_ref().map(|p| p.characters) else {
            return;
        };
        let p = self.palette();
        let mut confirmed = false;
        let mut cancelled = false;

        ui.overlay(Place::Fill)
            .fill()
            .center()
            .p(16)
            .bg(Color::hex(0x0f172a).alpha(0.38))
            .children(|ui| {
                let (_, card_resp) = ui
                    .column()
                    .w_fill()
                    .max_w(432)
                    .p(22)
                    .gap(16)
                    .rounded(16)
                    .bg(Color::hex(p.surface))
                    .border(1, Color::hex(p.line))
                    .shadow(24, 8, Color::hex(p.ink).alpha(0.16))
                    .children_with_response(|ui| {
                        ui.row().w_fill().gap(10).children(|ui| {
                            ui.row()
                                .center()
                                .size(34, 34)
                                .rounded(10)
                                .bg(Color::hex(p.accent_soft))
                                .border(1, Color::hex(p.accent_line))
                                .children(|ui| {
                                    ui.icon(IconName::Alert)
                                        .size(16)
                                        .text_color(Color::hex(p.accent));
                                });
                            ui.text("确认发送长文本")
                                .text_size(17)
                                .font_bold()
                                .text_color(Color::hex(p.ink));
                        });
                        ui.text(format_args!(
                            "即将向模型发送 {} 字（含上下文及对话历史），超过 {} 字。确认后才会上传。按 Enter 确认，Esc 取消。",
                            characters,
                            Request::TEXT_CONFIRMATION_LIMIT
                        ))
                        .text_size(13.5)
                        .line_height(22)
                        .text_color(Color::hex(p.ink_soft))
                        .w_fill();
                        ui.row().w_fill().justify_end().gap(8).children(|ui| {
                            let cancel_resp = elevated_white_pill(
                                ui,
                                p,
                                IconName::Close,
                                "取消",
                                false,
                                None,
                                None,
                            );
                            self.record_rect("upload-cancel", cancel_resp.rect());
                            if cancel_resp.clicked() {
                                cancelled = true;
                            }
                            let confirm_resp = primary_pill_btn(
                                ui,
                                p,
                                IconName::Check,
                                "确认发送",
                                false,
                                None,
                            );
                            self.record_rect("upload-confirm", confirm_resp.rect());
                            if confirm_resp.clicked() {
                                confirmed = true;
                            }
                        });
                    });
                self.record_rect("upload-confirmation-card", card_resp.rect());
            });

        if cancelled {
            self.cancel_upload();
        } else if confirmed {
            self.confirm_upload();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_thinking_panel(
        &mut self,
        ui: &mut Ui<'_>,
        id_prefix: &'static str,
        key: usize,
        reasoning_doc: &MarkdownDoc,
        expanded: bool,
        streaming_reasoning: bool,
        char_count: usize,
        pulse_phase: u8,
    ) -> (bool, Option<MarkdownAction>) {
        let p = self.palette();
        let prog = ui.animate_with(
            (id_prefix, key),
            if expanded { 1.0 } else { 0.0 },
            reveal_motion(),
        );
        let mut toggled = false;
        let mut md_action = None;

        ui.column()
            .w_fill()
            .px(13)
            .py(10)
            .rounded(11)
            .bg(Color::hex(p.source_bg))
            .border(1, Color::hex(p.line))
            .hover(|s| s.border(1, Color::hex(p.line_strong)))
            .children(|ui| {
                let (_, header_resp) = ui.row().w_fill().gap(8).children_with_response(|ui| {
                    ui.row()
                        .center()
                        .size(22, 22)
                        .rounded(6)
                        .bg(Color::hex(p.accent_soft))
                        .children(|ui| {
                            ui.icon(IconName::Lightbulb)
                                .size(13)
                                .text_color(Color::hex(p.accent));
                        });
                    if streaming_reasoning {
                        live_dot(ui, p.accent, pulse_opacity(pulse_phase));
                        ui.text("正在深度思考…")
                            .text_size(13)
                            .font_semibold()
                            .text_color(Color::hex(p.accent));
                    } else {
                        ui.text("思考过程")
                            .text_size(13)
                            .font_semibold()
                            .text_color(Color::hex(p.ink));
                        ui.row()
                            .px(7)
                            .py(1)
                            .rounded_full()
                            .bg(Color::hex(p.canvas))
                            .children(|ui| {
                                ui.text(format_args!("{char_count} 字"))
                                    .text_size(11.5)
                                    .font_medium()
                                    .text_color(Color::hex(p.muted));
                            });
                    }
                    ui.spacer();
                    ui.icon(if expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(14.5)
                    .text_color(Color::hex(p.muted));
                });
                if header_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                #[cfg(all(test, feature = "ui-tests"))]
                self.record_rect(format!("{id_prefix}-{key}"), header_resp.rect());
                if header_resp.clicked() {
                    toggled = true;
                }

                if prog > 0.01 {
                    ui.column()
                        .w_fill()
                        .pt(8)
                        .mt(8)
                        .opacity(prog)
                        .children(|ui| {
                            ui.row().w_fill().h(1).mb(9).bg(Color::hex(p.line_soft));
                            ui.row().w_fill().items_stretch().gap(11).children(|ui| {
                                ui.column()
                                    .w(2.5)
                                    .h_fill()
                                    .rounded(2)
                                    .bg(Color::hex(p.accent_line));
                                ui.column().w_fill().children(|ui| {
                                    let style = markdown_style(p, 13.0, 24.0);
                                    let style = MarkdownStyle {
                                        ink: Color::hex(p.ink_soft),
                                        ..style
                                    };
                                    md_action = reasoning_doc.render(ui, style);
                                });
                            });
                        });
                }
            });

        (toggled, md_action)
    }

    fn render_source_block(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let (_, win_h) = ui.window_size();
        let compact = win_h < 380.0;
        let expanded_height = (win_h * 0.25).min(140.0);
        // Keep a full output line visible even at the minimum window height.
        let preview_lines = if win_h < 340.0 {
            1.0
        } else if win_h < 420.0 {
            2.0
        } else {
            3.0
        };
        let collapsed_height = SOURCE_LINE_HEIGHT * preview_lines;
        let expand_frac = ui.animate_with(
            "source-expand",
            if self.source_expanded { 1.0 } else { 0.0 },
            reveal_motion(),
        );
        let animated_max_h = collapsed_height + (expanded_height - collapsed_height) * expand_frac;
        let char_count = self.source.chars().count();
        let source_copied = self.is_copied("source");
        let source_empty = self.source.is_empty();

        let mut toggle_expand = false;
        let mut do_copy = false;
        let mut do_search = false;
        let mut do_edit = false;
        let mut measured_overflow = self.source_overflow;

        // Inset alabaster source card resting on pure white canvas
        ui.column()
            .w_fill()
            .px(if compact { 12 } else { 16 })
            .pt(if compact { 6 } else { 12 })
            .pb(if compact { 2 } else { 4 })
            .bg(Color::hex(p.surface))
            .children(|ui| {
                ui.column()
                    .w_fill()
                    .gap(if compact { 5 } else { 7 })
                    .px(if compact { 12 } else { 15 })
                    .py(if compact { 7 } else { 11 })
                    .rounded(12)
                    .bg(Color::hex(p.source_bg))
                    .border(1, Color::hex(p.line))
                    .children(|ui| {
                        ui.row().w_fill().gap(4).children(|ui| {
                            ui.row().gap(7).children(|ui| {
                                ui.text("原文")
                                    .text_size(11.5)
                                    .font_semibold()
                                    .text_color(Color::hex(p.muted));
                                if char_count > 0 {
                                    ui.row()
                                        .px(7)
                                        .py(1)
                                        .rounded_full()
                                        .bg(Color::hex(p.canvas))
                                        .children(|ui| {
                                            ui.text(format_args!("{char_count} 字"))
                                                .text_size(11.0)
                                                .font_medium()
                                                .text_color(Color::hex(p.muted));
                                        });
                                }
                            });
                            ui.spacer();
                            if self.source_overflow || self.source_expanded {
                                let (_, exp_resp) = ui
                                    .row()
                                    .center()
                                    .gap(3.5)
                                    .h(26)
                                    .px(8)
                                    .rounded(7)
                                    .hover(|s| s.bg(Color::hex(p.canvas)))
                                    .children_with_response(|ui| {
                                        ui.text(if self.source_expanded {
                                            "收起"
                                        } else {
                                            "展开"
                                        })
                                        .text_size(12)
                                        .font_medium()
                                        .text_color(Color::hex(p.ink_soft));
                                        ui.icon(if self.source_expanded {
                                            IconName::ChevronUp
                                        } else {
                                            IconName::ChevronDown
                                        })
                                        .size(13.5)
                                        .text_color(Color::hex(p.ink_soft));
                                    });
                                if exp_resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                self.record_rect("expand-source", exp_resp.rect());
                                if exp_resp.clicked() {
                                    toggle_expand = true;
                                }
                            }

                            let copy_resp = quiet_action_pill(
                                ui,
                                p,
                                if source_copied {
                                    IconName::Check
                                } else {
                                    IconName::Copy
                                },
                                None,
                                false,
                                source_copied,
                                source_empty,
                                Some("复制原文"),
                            );
                            if !source_empty && copy_resp.clicked() {
                                do_copy = true;
                            }

                            let search_tip = tooltip_label("联网搜索", Some("F"));
                            let search_resp = quiet_action_pill(
                                ui,
                                p,
                                IconName::Search,
                                None,
                                false,
                                false,
                                source_empty,
                                Some(&search_tip),
                            );
                            if !source_empty && search_resp.clicked() {
                                do_search = true;
                            }

                            let edit_tip = tooltip_label("编辑原文", Some("E"));
                            let edit_resp = quiet_action_pill(
                                ui,
                                p,
                                IconName::Edit,
                                None,
                                false,
                                false,
                                false,
                                Some(&edit_tip),
                            );
                            self.record_rect("edit-source", edit_resp.rect());
                            if edit_resp.clicked() {
                                do_edit = true;
                            }
                        });

                        // Source preview area
                        let (_, preview_box_resp) =
                            ui.column().w_fill().children_with_response(|ui| {
                                let scrollbar = if self.source_expanded {
                                    Scrollbar::Auto
                                } else {
                                    Scrollbar::Never
                                };
                                let (_, preview_resp) = ui
                                    .scroll()
                                    .w_fill()
                                    .max_h(animated_max_h)
                                    .scrollbar(scrollbar)
                                    .children_with_response(|ui| {
                                        if source_empty {
                                            let (_, click_resp) =
                                                ui.row().w_fill().children_with_response(|ui| {
                                                    ui.text("点击编辑或按 E 输入原文…")
                                                        .text_size(SOURCE_FONT_SIZE)
                                                        .line_height(SOURCE_LINE_HEIGHT)
                                                        .text_color(Color::hex(p.faint))
                                                        .w_fill();
                                                });
                                            if click_resp.hovered() {
                                                ui.set_cursor(CursorIcon::Pointer);
                                            }
                                            if click_resp.clicked() {
                                                do_edit = true;
                                            }
                                        } else {
                                            ui.text(&self.source)
                                                .text_size(SOURCE_FONT_SIZE)
                                                .line_height(SOURCE_LINE_HEIGHT)
                                                .text_color(Color::hex(p.ink_soft))
                                                .selectable()
                                                .w_fill();
                                        }
                                    });
                                if !self.source_expanded {
                                    ui.set_scroll_offset(&preview_resp, 0.0);
                                }
                                if let Some(metrics) = ui.scroll_metrics(&preview_resp) {
                                    measured_overflow =
                                        !source_empty && metrics.extent > collapsed_height + 0.5;
                                }

                                if self.source_overflow && !self.source_expanded {
                                    ui.row().absolute().bottom(0).inset_x(0).h(20).bg_gradient(
                                        Gradient::linear(
                                            180.0,
                                            Color::hex(p.source_bg).alpha(0.0),
                                            Color::hex(p.source_bg),
                                        ),
                                    );
                                }
                            });
                        self.record_rect("source-preview", preview_box_resp.rect());
                    });
            });

        self.source_overflow = measured_overflow;
        if toggle_expand {
            self.source_expanded = !self.source_expanded;
        }
        if do_copy {
            self.copy(self.source.clone(), "source");
        }
        if do_search {
            self.search();
        }
        if do_edit {
            self.edit_source();
        }
    }

    fn render_source_edit_view(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let draft_chars = self.source_draft.chars().count();
        let mut do_cancel = false;
        let mut do_apply = false;

        if self.focused_input == Some(InputKind::SourceEditor)
            && has_command_enter(ui)
            && ui.take_key(Key::Enter)
        {
            do_apply = true;
        }

        ui.column()
            .fill()
            .gap(14)
            .p(20)
            .bg(Color::hex(p.surface))
            .children(|ui| {
                ui.row().w_fill().gap(9).children(|ui| {
                    ui.row()
                        .center()
                        .size(30, 30)
                        .rounded(9)
                        .bg(Color::hex(p.canvas))
                        .children(|ui| {
                            ui.icon(IconName::Edit)
                                .size(14.5)
                                .text_color(Color::hex(p.ink));
                        });
                    ui.text("编辑原文")
                        .text_size(16.5)
                        .font_bold()
                        .text_color(Color::hex(p.ink));
                    ui.row()
                        .px(8)
                        .py(2)
                        .rounded_full()
                        .bg(Color::hex(p.canvas))
                        .children(|ui| {
                            ui.text(format_args!("{draft_chars} 字"))
                                .text_size(12)
                                .font_semibold()
                                .text_color(Color::hex(p.muted));
                        });
                    ui.spacer();
                    shortcut_item(ui, p, "Ctrl+Enter", "应用");
                    shortcut_item(ui, p, "Esc", "取消");
                });

                ui.column()
                    .w_fill()
                    .p(12)
                    .rounded(13)
                    .bg(Color::hex(p.surface))
                    .border(1, Color::hex(p.accent_ring).alpha(0.65))
                    .ring(3, Color::hex(p.accent_ring).alpha(0.14))
                    .shadow(10, 3, Color::hex(p.ink).alpha(0.06))
                    .children(|ui| {
                        let body_theme = ui.theme().with_font_size(BODY_FONT_SIZE);
                        let resp = ui.with_theme(body_theme, |ui| {
                            ui.textarea(&mut self.source_draft)
                                .multiline(4)
                                .max_rows(11)
                                .placeholder("输入或粘贴需要翻译、解释的内容…")
                                .unframed()
                                .w_fill()
                                .response()
                        });
                        self.sync_focus(ui, InputKind::SourceEditor, &resp);
                    });

                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    let cancel_resp =
                        elevated_white_pill(ui, p, IconName::Close, "取消", false, None, None);
                    if cancel_resp.clicked() {
                        do_cancel = true;
                    }
                    let apply_resp =
                        primary_pill_btn(ui, p, IconName::Sparkle, "应用并重新生成", false, None);
                    if apply_resp.clicked() {
                        do_apply = true;
                    }
                });
            });

        if do_cancel {
            self.editing_source = false;
            self.request_focus(FocusTarget::Clear);
        } else if do_apply {
            self.apply_source();
        }
    }

    fn render_result_view(&mut self, ui: &mut Ui<'_>) {
        let pal = self.palette();
        let i = index(self.tab);
        let (win_w, win_h) = ui.window_size();
        let narrow = win_w < 500.0;
        let compact = win_h < 380.0;
        let pulse_phase = self.pulse_phase();

        let has_content = !self.pages[i].state.result.is_empty()
            || !self.pages[i].state.reasoning.is_empty()
            || self.pages[i].state.loading
            || self.pages[i].state.error.is_some();
        let result_copied = self.is_copied("result");
        let section_title = if i == 0 { "译文" } else { "解释" };
        let speed = self.pages[i].state.speed_label();
        let loading = self.pages[i].state.loading;
        let cached = self.pages[i].state.cached;
        let result_empty = self.pages[i].state.result.is_empty();
        let reasoning_empty = self.pages[i].state.reasoning.is_empty();
        let reasoning_chars = self.pages[i].state.reasoning.chars().count();
        let reason_expanded = self.pages[i].reason_expanded;
        let error_text = self.pages[i].state.error.clone();
        let waiting_first = loading && result_empty;
        let status_text = if result_empty {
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

        let mut do_copy = false;
        let mut do_toggle_reason = false;
        let mut do_edit_source = false;
        let mut do_retry = false;
        let mut md_action = None;

        ui.column()
            .fill()
            .bg(Color::hex(pal.surface))
            .children(|ui| {
                // Pinned result header strip — crisp editorial metadata & elevated Copy action
                if has_content {
                    ui.row()
                        .w_fill()
                        .px(20)
                        .pt(if compact { 6 } else { 10 })
                        .pb(if compact { 4 } else { 6 })
                        .gap(8)
                        .children(|ui| {
                            ui.row().gap(7).children(|ui| {
                                ui.row()
                                    .w(2.5)
                                    .h(12)
                                    .rounded(2)
                                    .bg(Color::hex(if loading {
                                        pal.accent
                                    } else {
                                        pal.line_strong
                                    }));
                                ui.text(section_title)
                                    .text_size(12.0)
                                    .font_semibold()
                                    .text_color(Color::hex(pal.muted));
                            });
                            if cached && !loading {
                                ui.row()
                                    .gap(4)
                                    .px(8)
                                    .py(2)
                                    .rounded_full()
                                    .bg(Color::hex(SUCCESS_SOFT))
                                    .border(1, Color::hex(SUCCESS_LINE))
                                    .children(|ui| {
                                        ui.icon(IconName::Check)
                                            .size(12)
                                            .text_color(Color::hex(SUCCESS));
                                        ui.text("本地缓存")
                                            .text_size(11.5)
                                            .font_semibold()
                                            .text_color(Color::hex(SUCCESS));
                                    });
                            }
                            if !cached && !loading && !speed.is_empty() && !narrow {
                                ui.row()
                                    .px(8)
                                    .py(2)
                                    .rounded_full()
                                    .bg(Color::hex(pal.source_bg))
                                    .border(1, Color::hex(pal.line_soft))
                                    .children(|ui| {
                                        ui.text(&speed)
                                            .text_size(11.5)
                                            .font_medium()
                                            .text_color(Color::hex(pal.muted));
                                    });
                            }
                            if loading {
                                ui.row()
                                    .gap(6)
                                    .px(9)
                                    .py(2.5)
                                    .rounded_full()
                                    .bg(Color::hex(pal.accent_soft))
                                    .border(1, Color::hex(pal.accent_line))
                                    .children(|ui| {
                                        live_dot(
                                            ui,
                                            pal.accent,
                                            if waiting_first {
                                                pulse_opacity(pulse_phase)
                                            } else {
                                                1.0
                                            },
                                        );
                                        ui.text(status_text)
                                            .text_size(12.0)
                                            .font_semibold()
                                            .text_color(Color::hex(pal.accent));
                                    });
                            }
                            ui.spacer();
                            if !result_empty {
                                let copy_tip = tooltip_label("复制结果", Some("Y"));
                                let copy_resp = elevated_white_pill(
                                    ui,
                                    pal,
                                    if result_copied {
                                        IconName::Check
                                    } else {
                                        IconName::Copy
                                    },
                                    if result_copied { "已复制" } else { "复制" },
                                    result_copied,
                                    None,
                                    Some(&copy_tip),
                                );
                                self.record_rect("copy-result", copy_resp.rect());
                                if copy_resp.clicked() {
                                    do_copy = true;
                                }
                            }
                        });
                }

                // Independent scrolling pure white reading surface
                let (scroll_resp, viewport_resp) =
                    ui.column().fill().children_with_response(|ui| {
                        ui.key(("result-scroll", i), |ui| {
                            let (_, resp) = ui.scroll().fill().children_with_response(|ui| {
                                ui.column()
                                    .w_fill()
                                    .px(20)
                                    .when(has_content, |s| s.pt(6).pb(22))
                                    .when(!has_content, |s| s.py(18))
                                    .gap(12)
                                    .children(|ui| {
                                        if !reasoning_empty {
                                            let reason_doc =
                                                std::mem::take(&mut self.pages[i].reason);
                                            let (toggled, act) = self.render_thinking_panel(
                                                ui,
                                                "result-reasoning",
                                                i,
                                                &reason_doc,
                                                reason_expanded,
                                                loading && result_empty,
                                                reasoning_chars,
                                                pulse_phase,
                                            );
                                            self.pages[i].reason = reason_doc;
                                            if toggled {
                                                do_toggle_reason = true;
                                            }
                                            if act.is_some() {
                                                md_action = act;
                                            }
                                        }

                                        if loading && result_empty && reasoning_empty {
                                            skeleton_lines(ui, pal, pulse_phase);
                                        }

                                        if !result_empty {
                                            if i == 0 {
                                                ui.text(&self.pages[0].state.result)
                                                    .text_size(TRANSLATION_FONT_SIZE)
                                                    .line_height(TRANSLATION_LINE_HEIGHT)
                                                    .text_color(Color::hex(pal.ink))
                                                    .selectable()
                                                    .w_fill();
                                            } else {
                                                let style = markdown_style(
                                                    pal,
                                                    BODY_FONT_SIZE,
                                                    BODY_LINE_HEIGHT,
                                                );
                                                let act = self.pages[i].body.render(ui, style);
                                                if act.is_some() {
                                                    md_action = act;
                                                }
                                            }
                                        }

                                        if !has_content {
                                            ui.column()
                                                .w_fill()
                                                .py(if compact { 18 } else { 44 })
                                                .items_center()
                                                .gap(12)
                                                .children(|ui| {
                                                    empty_state_emblem(ui, pal, tab_icon(self.tab));
                                                    ui.column().items_center().gap(4).children(
                                                        |ui| {
                                                            ui.text(if i == 0 {
                                                                "随时开始翻译"
                                                            } else {
                                                                "随时深度解读"
                                                            })
                                                            .text_size(17.5)
                                                            .font_semibold()
                                                            .text_color(Color::hex(pal.ink));
                                                            ui.text(
                                                                "划词即可触发，或点击下方输入一段文本",
                                                            )
                                                            .text_size(13.5)
                                                            .font_medium()
                                                            .text_color(Color::hex(pal.muted));
                                                        },
                                                    );
                                                    let btn = elevated_white_pill(
                                                        ui,
                                                        pal,
                                                        IconName::Edit,
                                                        "输入原文",
                                                        false,
                                                        Some("E"),
                                                        None,
                                                    );
                                                    if btn.clicked() {
                                                        do_edit_source = true;
                                                    }
                                                });
                                        }

                                        if let Some(err) = &error_text {
                                            ui.row()
                                                .w_fill()
                                                .items_start()
                                                .p(12)
                                                .gap(10)
                                                .rounded(11)
                                                .bg(Color::hex(DANGER_SOFT))
                                                .border(1, Color::hex(DANGER_LINE))
                                                .children(|ui| {
                                                    ui.icon(IconName::Alert)
                                                        .size(16)
                                                        .text_color(Color::hex(DANGER));
                                                    ui.text(err)
                                                        .text_size(13.5)
                                                        .line_height(20)
                                                        .text_color(Color::hex(DANGER))
                                                        .w_fill();
                                                    let retry_resp = elevated_white_pill(
                                                        ui,
                                                        pal,
                                                        IconName::Refresh,
                                                        "重试",
                                                        false,
                                                        None,
                                                        None,
                                                    );
                                                    if retry_resp.clicked() {
                                                        do_retry = true;
                                                    }
                                                });
                                        }
                                    });
                            });
                            resp
                        })
                    });

                if self.pages[i].pending_scroll_top {
                    self.pages[i].pending_scroll_top = false;
                    ui.set_scroll_offset(&scroll_resp, 0.0);
                }
                #[cfg(all(test, feature = "ui-tests"))]
                {
                    if let Some(req) = self.test_scroll_requests[i].take() {
                        ui.set_scroll_offset(&scroll_resp, req);
                    }
                    self.record_rect(format!("result-scroll-{i}"), viewport_resp.rect());
                    self.test_scroll_offsets[i] = ui.scroll_offset(&scroll_resp);
                    self.test_scroll_max[i] = ui
                        .scroll_metrics(&scroll_resp)
                        .map_or(0.0, |m| m.max_offset());
                }
                let _ = viewport_resp;
            });

        if do_copy {
            self.copy(self.pages[i].state.result.clone(), "result");
        }
        if do_toggle_reason {
            self.pages[i].reason_expanded = !self.pages[i].reason_expanded;
        }
        if do_edit_source {
            self.edit_source();
        }
        if do_retry {
            self.commit_model();
            self.start_current(true);
        }
        self.handle_markdown_action(md_action);
    }

    fn render_attachment(&mut self, ui: &mut Ui<'_>) {
        let pal = self.palette();
        self.ensure_preview_loaded();
        let has_shot = self.screenshot.is_some();
        let bitmap = self.preview_bitmap().cloned();
        let preview_open = self.preview && has_shot;
        let preview_prog = ui.animate_with(
            "vision-preview",
            if preview_open { 1.0 } else { 0.0 },
            reveal_motion(),
        );
        let (win_w, win_h) = ui.window_size();
        let compact = win_h < 380.0;
        let max_preview_h = ((win_h - 260.0) * 0.55).clamp(24.0, 220.0);

        let mut toggle_preview = false;
        let mut do_capture = false;
        let mut do_remove = false;

        ui.column()
            .w_fill()
            .px(if compact { 12 } else { 16 })
            .pt(if compact { 4 } else { 10 })
            .pb(if compact { 0 } else { 4 })
            .bg(Color::hex(pal.surface))
            .children(|ui| {
                ui.column()
                    .w_fill()
                    .px(if compact { 10 } else { 13 })
                    .py(if compact { 5 } else { 10 })
                    .gap(if compact { 5 } else { 8 })
                    .rounded(12)
                    .bg(Color::hex(pal.source_bg))
                    .border(1, Color::hex(pal.line))
                    .children(|ui| {
                        ui.row().w_fill().gap(10).children(|ui| {
                            if has_shot {
                                let (_, thumb_resp) = ui
                                    .row()
                                    .center()
                                    .size(52, 36)
                                    .p(2)
                                    .rounded(8)
                                    .bg(Color::hex(pal.surface))
                                    .border(
                                        1,
                                        Color::hex(if self.preview {
                                            pal.accent_ring
                                        } else {
                                            pal.line
                                        }),
                                    )
                                    .shadow(4, 1, Color::hex(pal.ink).alpha(0.06))
                                    .hover(|s| s.border(1, Color::hex(pal.line_strong)))
                                    .children_with_response(|ui| {
                                        if let Some(bmp) = &bitmap {
                                            let (w, h) =
                                                screenshot_preview::contain_size(bmp, 46.0, 30.0);
                                            ui.image(bmp).size(w, h);
                                        } else {
                                            ui.icon(IconName::Image)
                                                .size(16)
                                                .text_color(Color::hex(pal.ink_soft));
                                        }
                                    });
                                if thumb_resp.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                ui.tooltip(
                                    &thumb_resp,
                                    if self.preview {
                                        "收起大图预览"
                                    } else {
                                        "展开大图预览"
                                    },
                                );
                                self.record_rect("attachment-preview", thumb_resp.rect());
                                if thumb_resp.clicked() {
                                    toggle_preview = true;
                                }
                            } else {
                                ui.row()
                                    .center()
                                    .size(34, 34)
                                    .rounded(9)
                                    .bg(Color::hex(pal.surface))
                                    .border(1, Color::hex(pal.line))
                                    .shadow(4, 1, Color::hex(pal.ink).alpha(0.045))
                                    .children(|ui| {
                                        ui.icon(IconName::Image)
                                            .size(15.5)
                                            .text_color(Color::hex(pal.ink));
                                    });
                            }

                            ui.column().w_fill().gap(1).children(|ui| {
                                ui.text(if has_shot {
                                    "已附加截图"
                                } else {
                                    "截取屏幕区域"
                                })
                                .text_size(13.5)
                                .font_semibold()
                                .text_color(Color::hex(pal.ink));
                                ui.text(if has_shot {
                                    if self.preview {
                                        "点击缩略图收起预览"
                                    } else {
                                        "点击缩略图展开预览"
                                    }
                                } else {
                                    "识别文字、代码、报错或图表"
                                })
                                .text_size(12.0)
                                .font_medium()
                                .text_color(Color::hex(pal.muted));
                            });

                            let cap_resp = if !has_shot && !self.capturing {
                                elevated_white_pill(
                                    ui,
                                    pal,
                                    IconName::Camera,
                                    "截图分析",
                                    false,
                                    None,
                                    None,
                                )
                            } else {
                                quiet_action_pill(
                                    ui,
                                    pal,
                                    IconName::Camera,
                                    Some(if self.capturing {
                                        "截图中…"
                                    } else {
                                        "重截"
                                    }),
                                    false,
                                    false,
                                    self.capturing,
                                    None,
                                )
                            };
                            if !self.capturing && cap_resp.clicked() {
                                do_capture = true;
                            }

                            if has_shot {
                                let rm_resp = quiet_action_pill(
                                    ui,
                                    pal,
                                    IconName::Close,
                                    None,
                                    false,
                                    false,
                                    false,
                                    Some("移除截图"),
                                );
                                if rm_resp.clicked() {
                                    do_remove = true;
                                }
                            }
                        });

                        if preview_prog > 0.01
                            && let Some(bmp) = &bitmap
                        {
                            let avail_w = (win_w - 64.0).max(80.0);
                            let cur_max_h = (max_preview_h * preview_prog).max(1.0);
                            let (img_w, img_h) =
                                screenshot_preview::contain_size(bmp, avail_w, cur_max_h);
                            ui.row()
                                .w_fill()
                                .center()
                                .p(6)
                                .rounded(10)
                                .bg(Color::hex(pal.surface))
                                .border(1, Color::hex(pal.line))
                                .shadow(6, 2, Color::hex(pal.ink).alpha(0.05))
                                .opacity(preview_prog)
                                .children(|ui| {
                                    ui.image(bmp).size(img_w, img_h);
                                });
                        }
                    });
            });

        if toggle_preview {
            self.preview = !self.preview;
        }
        if do_capture {
            self.capture();
        }
        if do_remove {
            self.pages[3].clear();
            self.set_screenshot(None);
            self.preview = false;
        }
    }

    fn render_conversation(&mut self, ui: &mut Ui<'_>) {
        let pal = self.palette();
        let i = index(self.tab);
        let loading = self.pages[i].state.loading;
        let entry_count = self.pages[i].state.entries.len();
        let last_ix = entry_count.saturating_sub(1);
        let pulse_phase = self.pulse_phase();
        let waiting_first = loading
            && self.pages[i]
                .state
                .entries
                .last()
                .is_none_or(|e| e.role != "assistant" || e.content.is_empty());
        let include_ctx = self.pages[i].state.include_context;
        let error_text = self.pages[i].state.error.clone();
        let has_source_ctx = i == 2 && include_ctx && !self.source.trim().is_empty();

        let mut copy_msg: Option<(String, String)> = None;
        let mut start_edit_msg: Option<usize> = None;
        let mut cancel_edit_msg = false;
        let mut apply_edit_msg = false;
        let mut toggle_reason_idx: Option<usize> = None;
        let mut regen_msg_idx: Option<usize> = None;
        let mut md_action = None;
        let mut reply_rect_for_scroll: Option<Rect> = None;
        let pending_reply_idx = self.pages[i].pending_reply_scroll;

        if self.editing_message.is_some()
            && self.focused_input == Some(InputKind::MessageEditor)
            && has_command_enter(ui)
            && ui.take_key(Key::Enter)
        {
            apply_edit_msg = true;
        }

        let (scroll_resp, viewport_resp) = ui
            .column()
            .fill()
            .bg(Color::hex(pal.surface))
            .children_with_response(|ui| {
                ui.key(("chat-scroll", i), |ui| {
                    let (_, resp) = ui.scroll().fill().children_with_response(|ui| {
                        ui.column().w_fill().px(20).py(16).gap(16).children(|ui| {
                            if entry_count == 0 {
                                ui.column()
                                    .w_fill()
                                    .py(40)
                                    .items_center()
                                    .gap(12)
                                    .children(|ui| {
                                        empty_state_emblem(ui, pal, tab_icon(self.tab));
                                        ui.column().items_center().gap(4).children(|ui| {
                                            ui.text(if i == 3 {
                                                "视觉分析与追问"
                                            } else {
                                                "开始一段对话"
                                            })
                                            .text_size(17.5)
                                            .font_semibold()
                                            .text_color(Color::hex(pal.ink));
                                            ui.text(if i == 3 {
                                                "截图发给视觉模型，分析文字、报错、代码或图表"
                                            } else {
                                                "围绕选中的内容继续追问，或自由探讨任何问题"
                                            })
                                            .text_size(13.5)
                                            .font_medium()
                                            .text_color(Color::hex(pal.muted));
                                        });
                                        if has_source_ctx {
                                            ui.row()
                                                .mt(2)
                                                .px(11)
                                                .py(5)
                                                .gap(6)
                                                .rounded_full()
                                                .bg(Color::hex(pal.accent_soft))
                                                .border(1, Color::hex(pal.accent_line))
                                                .children(|ui| {
                                                    ui.icon(IconName::Link)
                                                        .size(13.5)
                                                        .text_color(Color::hex(pal.accent));
                                                    ui.text("已自动关联当前原文上下文")
                                                        .text_size(12.5)
                                                        .font_semibold()
                                                        .text_color(Color::hex(pal.accent));
                                                });
                                        }
                                    });
                            }

                            // Transcript entries
                            for n in 0..entry_count {
                                let user = self.pages[i].state.entries[n].role == "user";
                                let editing = self.editing_message == Some((self.tab, n));
                                let msg_tag = format!("msg-{i}-{n}");
                                let copied = self.is_copied(&msg_tag);
                                let is_streaming_here = loading && !user && n == last_ix;
                                let has_reasoning =
                                    !self.pages[i].state.entries[n].reasoning.is_empty();
                                let reason_expanded = self.pages[i].state.entries[n].expanded;
                                let reason_chars =
                                    self.pages[i].state.entries[n].reasoning.chars().count();
                                let content_empty =
                                    self.pages[i].state.entries[n].content.is_empty();

                                let msg_resp = ui.key(("msg", i, n), |ui| {
                                    let (_, resp) = ui
                                        .column()
                                        .w_fill()
                                        .gap(6)
                                        .when(user && !editing, |c| c.items_end())
                                        .children_with_response(|ui| {
                                            if !user {
                                                ui.row().gap(7).children(|ui| {
                                                    ui.row()
                                                        .center()
                                                        .size(22, 22)
                                                        .rounded(7)
                                                        .bg_gradient(Gradient::linear(
                                                            180.0,
                                                            Color::hex(pal.primary_top),
                                                            Color::hex(pal.primary),
                                                        ))
                                                        .children(|ui| {
                                                            ui.icon(IconName::Sparkle)
                                                                .size(12)
                                                                .text_color(Color::hex(0xffffff));
                                                        });
                                                    ui.text("Pop Translate")
                                                        .text_size(12.5)
                                                        .font_semibold()
                                                        .text_color(Color::hex(pal.ink_soft));
                                                    if is_streaming_here {
                                                        live_dot(
                                                            ui,
                                                            pal.accent,
                                                            if waiting_first {
                                                                pulse_opacity(pulse_phase)
                                                            } else {
                                                                1.0
                                                            },
                                                        );
                                                    }
                                                });
                                            }

                                            if editing {
                                                ui.column()
                                                    .w_fill()
                                                    .p(11)
                                                    .gap(8)
                                                    .rounded(13)
                                                    .bg(Color::hex(pal.surface))
                                                    .border(
                                                        1,
                                                        Color::hex(pal.accent_ring).alpha(0.65),
                                                    )
                                                    .ring(
                                                        3,
                                                        Color::hex(pal.accent_ring).alpha(0.14),
                                                    )
                                                    .shadow(10, 3, Color::hex(pal.ink).alpha(0.06))
                                                    .children(|ui| {
                                                        let edit_resp = ui
                                                            .textarea(&mut self.message_draft)
                                                            .multiline(2)
                                                            .max_rows(7)
                                                            .unframed()
                                                            .w_fill()
                                                            .response();
                                                        self.sync_focus(
                                                            ui,
                                                            InputKind::MessageEditor,
                                                            &edit_resp,
                                                        );
                                                        ui.row().w_fill().gap(8).children(|ui| {
                                                            shortcut_item(
                                                                ui,
                                                                pal,
                                                                "Ctrl+Enter",
                                                                "保存",
                                                            );
                                                            ui.spacer();
                                                            if ui
                                                                .button("取消")
                                                                .ghost()
                                                                .small()
                                                                .clicked()
                                                            {
                                                                cancel_edit_msg = true;
                                                            }
                                                            let save_resp = primary_pill_btn(
                                                                ui,
                                                                pal,
                                                                IconName::Send,
                                                                "保存并重发",
                                                                false,
                                                                None,
                                                            );
                                                            if save_resp.clicked() {
                                                                apply_edit_msg = true;
                                                            }
                                                        });
                                                    });
                                            } else {
                                                if has_reasoning && n < self.pages[i].rows.len() {
                                                    let reason_doc = std::mem::take(
                                                        &mut self.pages[i].rows[n].reason,
                                                    );
                                                    let (toggled, act) = self
                                                        .render_thinking_panel(
                                                            ui,
                                                            "reasoning",
                                                            n,
                                                            &reason_doc,
                                                            reason_expanded,
                                                            is_streaming_here && content_empty,
                                                            reason_chars,
                                                            pulse_phase,
                                                        );
                                                    self.pages[i].rows[n].reason = reason_doc;
                                                    if toggled {
                                                        toggle_reason_idx = Some(n);
                                                    }
                                                    if act.is_some() {
                                                        md_action = act;
                                                    }
                                                }

                                                if is_streaming_here
                                                    && content_empty
                                                    && !has_reasoning
                                                {
                                                    skeleton_lines(ui, pal, pulse_phase);
                                                }

                                                if !content_empty {
                                                    if user {
                                                        let bubble_max_w =
                                                            (ui.window_size().0 * 0.80).max(200.0);
                                                        ui.column()
                                                            .max_w(bubble_max_w)
                                                            .px(15)
                                                            .py(10)
                                                            .rounded(16)
                                                            .rounded_tr(5)
                                                            .bg(Color::hex(pal.canvas))
                                                            .border(1, Color::hex(pal.line))
                                                            .children(|ui| {
                                                                ui.text(
                                                                    &self.pages[i].state.entries[n]
                                                                        .content,
                                                                )
                                                                .text_size(14)
                                                                .line_height(25)
                                                                .text_color(Color::hex(pal.ink))
                                                                .selectable();
                                                            });
                                                    } else if n < self.pages[i].rows.len() {
                                                        let style = markdown_style(
                                                            pal,
                                                            BODY_FONT_SIZE,
                                                            BODY_LINE_HEIGHT,
                                                        );
                                                        let act = self.pages[i].rows[n]
                                                            .body
                                                            .render(ui, style);
                                                        if act.is_some() {
                                                            md_action = act;
                                                        }
                                                    }
                                                }

                                                if !content_empty {
                                                    ui.row().gap(2).children(|ui| {
                                                        let copy_resp = quiet_action_pill(
                                                            ui,
                                                            pal,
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
                                                            Some("复制"),
                                                        );
                                                        if copy_resp.clicked() {
                                                            copy_msg = Some((
                                                                self.pages[i].state.entries[n]
                                                                    .content
                                                                    .clone(),
                                                                msg_tag.clone(),
                                                            ));
                                                        }
                                                        if user {
                                                            let edit_resp = quiet_action_pill(
                                                                ui,
                                                                pal,
                                                                IconName::Edit,
                                                                None,
                                                                false,
                                                                false,
                                                                loading,
                                                                Some("编辑并重发"),
                                                            );
                                                            if !loading && edit_resp.clicked() {
                                                                start_edit_msg = Some(n);
                                                            }
                                                        } else {
                                                            let regen_resp = quiet_action_pill(
                                                                ui,
                                                                pal,
                                                                IconName::Refresh,
                                                                None,
                                                                false,
                                                                false,
                                                                loading,
                                                                Some("重新生成"),
                                                            );
                                                            if !loading && regen_resp.clicked() {
                                                                regen_msg_idx = Some(n);
                                                            }
                                                        }
                                                    });
                                                }
                                            }
                                        });
                                    resp
                                });

                                #[cfg(all(test, feature = "ui-tests"))]
                                self.record_rect(format!("message-{n}"), msg_resp.rect());
                                if pending_reply_idx == Some(n) {
                                    reply_rect_for_scroll = Some(msg_resp.rect());
                                }
                            }

                            if loading {
                                ui.row().gap(6).children(|ui| {
                                    live_dot(
                                        ui,
                                        pal.accent,
                                        if waiting_first {
                                            pulse_opacity(pulse_phase)
                                        } else {
                                            1.0
                                        },
                                    );
                                    ui.text(if self.thinking && i != 3 {
                                        "正在思考并回复…"
                                    } else {
                                        "正在生成回复…"
                                    })
                                    .text_size(13.5)
                                    .font_semibold()
                                    .text_color(Color::hex(pal.accent));
                                });
                            }

                            if let Some(err) = &error_text {
                                ui.row()
                                    .w_fill()
                                    .items_start()
                                    .p(12)
                                    .gap(10)
                                    .rounded(10)
                                    .bg(Color::hex(DANGER_SOFT))
                                    .border(1, Color::hex(DANGER_LINE))
                                    .children(|ui| {
                                        ui.icon(IconName::Alert)
                                            .size(16)
                                            .text_color(Color::hex(DANGER));
                                        ui.text(err)
                                            .text_size(13.5)
                                            .line_height(20)
                                            .text_color(Color::hex(DANGER))
                                            .w_fill();
                                    });
                            }
                        });
                    });
                    resp
                })
            });

        // Scroll behavior: reset on clear, or bring new reply top into view ONCE after layout.
        if self.pages[i].pending_scroll_top {
            self.pages[i].pending_scroll_top = false;
            ui.set_scroll_offset(&scroll_resp, 0.0);
        }
        let viewport = viewport_resp.rect();
        if let Some(reply_rect) = reply_rect_for_scroll
            && reply_rect.h > 0.0
            && viewport.h > 0.0
            && let Some(metrics) = ui.scroll_metrics(&scroll_resp)
        {
            let current = metrics.offset;
            let target =
                (current + (reply_rect.y - viewport.y) - 16.0).clamp(0.0, metrics.max_offset());
            ui.set_scroll_offset(&scroll_resp, target);
            self.pages[i].pending_reply_scroll = None;
        }
        #[cfg(all(test, feature = "ui-tests"))]
        {
            if let Some(req) = self.test_scroll_requests[i].take() {
                ui.set_scroll_offset(&scroll_resp, req);
            }
            self.record_rect(format!("chat-scroll-{i}"), viewport);
            self.test_scroll_offsets[i] = ui.scroll_offset(&scroll_resp);
            self.test_scroll_max[i] = ui
                .scroll_metrics(&scroll_resp)
                .map_or(0.0, |m| m.max_offset());
        }

        if let Some((text, tag)) = copy_msg {
            self.copy(text, tag);
        }
        if let Some(n) = start_edit_msg {
            self.edit_message(n);
        }
        if cancel_edit_msg {
            self.editing_message = None;
            self.request_focus(FocusTarget::Clear);
        }
        if apply_edit_msg {
            self.apply_message();
        }
        if let Some(n) = toggle_reason_idx {
            let e = &mut self.pages[i].state.entries[n];
            e.expanded = !e.expanded;
        }
        if let Some(n) = regen_msg_idx {
            if let Some(u) = self.pages[i].state.entries[..n]
                .iter()
                .rposition(|e| e.role == "user")
            {
                if let Some((history, input)) = self.pages[i].state.replay_request(u, None) {
                    let mut r = self.request(TABS[i]);
                    r.history = history;
                    r.input = input;
                    self.submit_request(r, RequestAction::Replay(u), None);
                }
            } else if i == 3 {
                self.analyze_vision();
            }
        }
        self.handle_markdown_action(md_action);
    }

    fn render_model_pill(&mut self, ui: &mut Ui<'_>) -> bool {
        let p = self.palette();
        let i = index(self.tab);
        let (win_w, _) = ui.window_size();
        let narrow = win_w < 500.0;
        let focused = self.focused_input == Some(InputKind::ModelInput);
        let input_w = if narrow { 96.0 } else { 140.0 };

        let mut submitted = false;
        let mut lost_focus = false;
        let mut toggle_preset = false;

        ui.row()
            .gap(6)
            .h(32)
            .pl(9)
            .pr(4)
            .rounded(9)
            .bg(Color::hex(if focused { p.surface } else { p.source_bg }))
            .border(
                1,
                if focused {
                    Color::hex(p.accent_ring).alpha(0.70)
                } else {
                    Color::hex(p.line)
                },
            )
            .when(focused, |r| {
                r.ring(2.5, Color::hex(p.accent_ring).alpha(0.14)).shadow(
                    6,
                    2,
                    Color::hex(p.ink).alpha(0.05),
                )
            })
            .children(|ui| {
                ui.icon(IconName::Cpu)
                    .size(14)
                    .text_color(Color::hex(if focused { p.ink } else { p.muted }));
                let compact_theme = ui.theme().with_font_size(12.5);
                let resp = ui.with_theme(compact_theme, |ui| {
                    ui.text_input(&mut self.model_draft)
                        .placeholder("模型名称")
                        .unframed()
                        .w(input_w)
                        .response()
                });
                self.sync_focus(ui, InputKind::ModelInput, &resp);
                self.record_rect("model-input", resp.rect());
                if resp.submitted() {
                    submitted = true;
                } else if resp.lost_focus() {
                    lost_focus = true;
                }

                let (_, preset_resp) = ui
                    .row()
                    .center()
                    .size(22, 22)
                    .rounded(6)
                    .hover(|s| s.bg(Color::hex(p.canvas_hover)))
                    .children_with_response(|ui| {
                        ui.icon(IconName::ArrowLeftRight)
                            .size(12.5)
                            .text_color(Color::hex(p.muted));
                    });
                if preset_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                ui.tooltip(&preset_resp, "切换预设模型");
                self.record_rect("model-preset", preset_resp.rect());
                if preset_resp.clicked() {
                    toggle_preset = true;
                }
            });

        if submitted {
            self.commit_model();
            self.request_focus(FocusTarget::Clear);
            ui.clear_focus();
            if matches!(self.tab, Tab::Translate | Tab::Explain) {
                self.start_current(false);
            }
            return true;
        }
        if lost_focus {
            self.commit_model();
        }
        if toggle_preset {
            let m = if self.pages[i].state.model == crate::config::DEFAULT_MODEL {
                "deepseek-v4-pro"
            } else {
                crate::config::DEFAULT_MODEL
            };
            self.pages[i].cancel();
            self.pages[i].state.model = m.into();
            self.model_draft = m.into();
            if i < 2 {
                self.start_current(true);
            }
        }
        false
    }

    fn render_mode_segmented(&mut self, ui: &mut Ui<'_>, vision: bool) {
        let p = self.palette();
        let slot = usize::from(vision);
        let detailed = if vision {
            self.vision_detailed
        } else {
            self.detailed
        };
        let active_ix = usize::from(detailed);
        let pill = self.mode_rects[slot].and_then(|rects| {
            let total_w = (rects[1].0 + rects[1].1).max(1.0);
            let (target_left, target_w) = rects[active_ix];
            let norm_left = ui.animate_with(
                ("mode-pill-left", slot),
                target_left / total_w,
                pill_motion(),
            );
            let norm_w =
                ui.animate_with(("mode-pill-width", slot), target_w / total_w, pill_motion());
            let w = norm_w * total_w;
            (w > 0.5).then_some((norm_left * total_w, w))
        });
        let has_rects = pill.is_some();
        let labels = if vision {
            ["智能", "详细"]
        } else {
            ["简短", "详细"]
        };
        let mut clicked = None;
        let mut measured = [Rect::new(0.0, 0.0, 0.0, 0.0); 2];

        ui.row()
            .p(2.5)
            .rounded(9)
            .bg(Color::hex(p.canvas))
            .children(|ui| {
                ui.row().gap(1).children(|ui| {
                    ui.key(("mode-pill", slot), |ui| {
                        if let Some((pill_left, pill_w)) = pill {
                            ui.row()
                                .absolute()
                                .top(0)
                                .bottom(0)
                                .left(pill_left)
                                .w(pill_w)
                                .rounded(6.5)
                                .bg(Color::hex(p.surface))
                                .border(1, Color::hex(p.ink).alpha(0.06))
                                .shadow(4, 1, Color::hex(p.ink).alpha(0.08));
                        }
                    });
                    for idx in [0usize, 1usize] {
                        let resp = ui.key(("mode-opt", slot, idx), |ui| {
                            let selected = active_ix == idx;
                            let (_, resp) = ui
                                .row()
                                .center()
                                .h(26)
                                .px(10)
                                .rounded(6.5)
                                .when(selected && !has_rects, |r| {
                                    r.bg(Color::hex(p.surface))
                                        .border(1, Color::hex(p.ink).alpha(0.06))
                                        .shadow(4, 1, Color::hex(p.ink).alpha(0.08))
                                })
                                .children_with_response(|ui| {
                                    ui.text(labels[idx])
                                        .text_size(12.5)
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(Color::hex(if selected {
                                            p.ink
                                        } else {
                                            p.muted
                                        }));
                                });
                            if resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            resp
                        });
                        measured[idx] = resp.rect();
                        if resp.clicked() {
                            clicked = Some(idx == 1);
                        }
                    }
                });
            });

        if measured[0].w > 0.5 && measured[1].w > 0.5 {
            let origin = measured[0].x;
            let next = [
                (measured[0].x - origin, measured[0].w),
                (measured[1].x - origin, measured[1].w),
            ];
            let changed = match self.mode_rects[slot] {
                None => true,
                Some(prev) => prev
                    .iter()
                    .zip(next.iter())
                    .any(|((pl, pw), (ml, mw))| (pl - ml).abs() > 0.5 || (pw - mw).abs() > 0.5),
            };
            if changed {
                self.mode_rects[slot] = Some(next);
            }
        }

        if let Some(next_detailed) = clicked {
            if vision {
                self.vision_detailed = next_detailed;
            } else {
                self.detailed = next_detailed;
            }
            self.commit_model();
            if vision {
                self.analyze_vision();
            } else {
                self.start_current(true);
            }
        }
    }

    fn render_footer(&mut self, ui: &mut Ui<'_>) -> bool {
        let p = self.palette();
        let i = index(self.tab);
        let loading = self.pages[i].state.loading;
        let speed = self.pages[i].state.speed_label();
        let (win_w, win_h) = ui.window_size();
        let narrow = win_w < 500.0;
        let composer_max_rows = if win_h < 360.0 { 2 } else { 4 };
        let mut handled_enter = false;

        ui.row().w_fill().h(1).bg(Color::hex(p.line_soft));

        if i < 2 {
            let mut do_thinking = false;
            let mut do_stop = false;
            let mut do_regen = false;

            let (_, footer_resp) = ui
                .flow()
                .w_fill()
                .gap_x(8)
                .gap_y(6)
                .px(16)
                .py(10)
                .bg(Color::hex(p.chrome))
                .children_with_response(|ui| {
                    handled_enter |= self.render_model_pill(ui);
                    let think_tip = tooltip_label("深度思考", Some("T"));
                    let think_resp = quiet_action_pill(
                        ui,
                        p,
                        IconName::Lightbulb,
                        Some("思考"),
                        self.thinking,
                        false,
                        false,
                        Some(&think_tip),
                    );
                    if think_resp.clicked() {
                        do_thinking = true;
                    }
                    if i == 1 {
                        self.render_mode_segmented(ui, false);
                    }
                    ui.spacer();
                    if loading {
                        let stop_tip = tooltip_label("停止生成", Some("Esc"));
                        let stop_resp =
                            primary_pill_btn(ui, p, IconName::Stop, "停止", true, Some(&stop_tip));
                        self.record_rect("stop", stop_resp.rect());
                        if stop_resp.clicked() {
                            do_stop = true;
                        }
                    } else {
                        let regen_tip = tooltip_label("重新生成", Some("R"));
                        let regen_resp = primary_pill_btn(
                            ui,
                            p,
                            IconName::Refresh,
                            if narrow { "重试" } else { "重新生成" },
                            false,
                            Some(&regen_tip),
                        );
                        self.record_rect("primary-action", regen_resp.rect());
                        if regen_resp.clicked() {
                            do_regen = true;
                        }
                    }
                });
            self.record_rect("footer", footer_resp.rect());

            if do_thinking {
                self.toggle_thinking();
            }
            if do_stop {
                self.stop();
            }
            if do_regen {
                self.commit_model();
                self.start_current(true);
            }
        } else {
            let composer_focused = self.focused_input == Some(InputKind::Composer);
            let include_ctx = self.pages[i].state.include_context;
            let mut do_send = false;
            let mut do_stop = false;
            let mut do_toggle_ctx = false;
            let mut do_thinking = false;
            let mut do_clear = false;

            // Plain Enter inside focused composer submits; Shift+Enter falls through to insert '\n'.
            if composer_focused && has_plain_enter(ui) && ui.take_key(Key::Enter) {
                do_send = true;
                handled_enter = true;
            }

            let compact_footer = win_h < 360.0;
            let (_, footer_resp) = ui
                .column()
                .w_fill()
                .gap(if compact_footer { 5 } else { 8 })
                .px(if compact_footer { 10 } else { 14 })
                .pt(if compact_footer { 6 } else { 10 })
                .pb(if compact_footer { 6 } else { 9 })
                .bg(Color::hex(p.source_bg))
                .children_with_response(|ui| {
                    // Elevated pure white composer card
                    ui.column()
                        .w_fill()
                        .rounded(14)
                        .bg(Color::hex(p.surface))
                        .border(
                            1,
                            if composer_focused {
                                Color::hex(p.accent_ring).alpha(0.60)
                            } else {
                                Color::hex(p.line)
                            },
                        )
                        .when(composer_focused, |c| {
                            c.ring(3, Color::hex(p.accent_ring).alpha(0.12))
                        })
                        .shadow(
                            if composer_focused { 12 } else { 6 },
                            if composer_focused { 3 } else { 2 },
                            Color::hex(p.ink).alpha(if composer_focused { 0.06 } else { 0.035 }),
                        )
                        .children(|ui| {
                            ui.column()
                                .w_fill()
                                .px(12)
                                .pt(if compact_footer { 5 } else { 8 })
                                .pb(2)
                                .children(|ui| {
                                    let resp = ui
                                        .textarea(&mut self.composer_text)
                                        .multiline(1)
                                        .max_rows(composer_max_rows)
                                        .placeholder("输入问题… Enter 发送，Shift+Enter 换行")
                                        .unframed()
                                        .w_fill()
                                        .response();
                                    self.sync_focus(ui, InputKind::Composer, &resp);
                                    self.record_rect("composer", resp.rect());
                                });

                            ui.row()
                                .w_fill()
                                .gap(4)
                                .px(8)
                                .pb(if compact_footer { 5 } else { 7 })
                                .pt(2)
                                .children(|ui| {
                                    let ctx_tip = tooltip_label(
                                        if include_ctx {
                                            "上下文：开（点击关闭）"
                                        } else {
                                            "上下文：关（点击开启）"
                                        },
                                        Some("X"),
                                    );
                                    let ctx_resp = quiet_action_pill(
                                        ui,
                                        p,
                                        IconName::Link,
                                        if narrow { None } else { Some("上下文") },
                                        include_ctx,
                                        false,
                                        false,
                                        Some(&ctx_tip),
                                    );
                                    if ctx_resp.clicked() {
                                        do_toggle_ctx = true;
                                    }

                                    if i == 2 {
                                        let think_tip = tooltip_label("深度思考", Some("T"));
                                        let think_resp = quiet_action_pill(
                                            ui,
                                            p,
                                            IconName::Lightbulb,
                                            if narrow { None } else { Some("思考") },
                                            self.thinking,
                                            false,
                                            false,
                                            Some(&think_tip),
                                        );
                                        if think_resp.clicked() {
                                            do_thinking = true;
                                        }
                                    }
                                    if i == 3 {
                                        self.render_mode_segmented(ui, true);
                                    }

                                    let clear_resp = quiet_action_pill(
                                        ui,
                                        p,
                                        IconName::Eraser,
                                        None,
                                        false,
                                        false,
                                        false,
                                        Some("清空全部对话与上下文"),
                                    );
                                    self.record_rect("clear-chat", clear_resp.rect());
                                    if clear_resp.clicked() {
                                        do_clear = true;
                                    }

                                    ui.spacer();

                                    if loading {
                                        let stop_tip = tooltip_label("停止生成", Some("Esc"));
                                        let stop_resp = primary_pill_btn(
                                            ui,
                                            p,
                                            IconName::Stop,
                                            "停止",
                                            true,
                                            Some(&stop_tip),
                                        );
                                        self.record_rect("stop", stop_resp.rect());
                                        if stop_resp.clicked() {
                                            do_stop = true;
                                        }
                                    } else {
                                        let send_tip = tooltip_label("发送消息", Some("Enter"));
                                        let send_resp = primary_pill_btn(
                                            ui,
                                            p,
                                            IconName::Send,
                                            "发送",
                                            false,
                                            Some(&send_tip),
                                        );
                                        self.record_rect("primary-action", send_resp.rect());
                                        if send_resp.clicked() {
                                            do_send = true;
                                        }
                                    }
                                });
                        });

                    // Slim meta row: inline model pill + telemetry
                    ui.row().w_fill().gap(8).px(2).children(|ui| {
                        handled_enter |= self.render_model_pill(ui);
                        ui.spacer();
                        if !speed.is_empty() {
                            ui.text(&speed)
                                .text_size(12.5)
                                .font_medium()
                                .text_color(Color::hex(p.muted));
                        }
                    });
                });
            self.record_rect("footer", footer_resp.rect());

            if do_toggle_ctx {
                self.pages[i].state.include_context = !self.pages[i].state.include_context;
                self.touch();
            }
            if do_thinking {
                self.toggle_thinking();
            }
            if do_clear {
                self.clear_context();
            }
            if do_stop {
                self.stop();
            }
            if do_send {
                self.send();
            }
        }
        handled_enter
    }

    fn render_history_view(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let Some(panel) = self.history_panel.as_ref() else {
            return;
        };
        let status = match &panel.entries {
            None => Some("正在读取历史记录…"),
            Some(Err(_)) => Some("无法读取历史记录"),
            Some(Ok(rows)) if rows.is_empty() => Some("暂无历史记录"),
            _ => None,
        };
        let selected_idx = panel.selected;
        let selected_meta = selected_idx.and_then(|idx| {
            panel
                .entries
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .and_then(|rows| rows.get(idx))
                .map(|e| {
                    if e.model.is_empty() {
                        e.last_used.clone()
                    } else {
                        format!("{} · {}", e.last_used, e.model)
                    }
                })
        });
        let row_count = panel
            .entries
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map_or(0, Vec::len);

        let mut go_back = false;
        let mut select_row: Option<usize> = None;
        let mut copy_req: Option<(String, &'static str)> = None;

        ui.column().fill().bg(Color::hex(p.surface)).children(|ui| {
            // History bar
            ui.row().w_fill().h(48).px(16).gap(8).children(|ui| {
                let back_tip = tooltip_label(
                    if selected_meta.is_some() {
                        "返回历史记录"
                    } else {
                        "关闭历史记录"
                    },
                    Some("Esc"),
                );
                let back_resp =
                    header_icon_btn(ui, p, IconName::ArrowLeft, false, false, &back_tip);
                self.record_rect("history-back", back_resp.rect());
                if back_resp.clicked() {
                    go_back = true;
                }
                ui.text(if selected_meta.is_some() {
                    "记录详情"
                } else {
                    "历史记录"
                })
                .text_size(15)
                .font_semibold()
                .text_color(Color::hex(p.ink));
                if selected_meta.is_none() && row_count > 0 {
                    ui.row()
                        .px(7)
                        .py(1.5)
                        .rounded_full()
                        .bg(Color::hex(p.canvas))
                        .children(|ui| {
                            ui.text(format_args!("{row_count} 条"))
                                .text_size(11.5)
                                .font_medium()
                                .text_color(Color::hex(p.muted));
                        });
                }
                ui.spacer();
                if let Some(meta) = &selected_meta {
                    ui.row()
                        .px(8)
                        .py(2)
                        .rounded_full()
                        .bg(Color::hex(p.source_bg))
                        .border(1, Color::hex(p.line_soft))
                        .children(|ui| {
                            ui.text(meta)
                                .text_size(11.5)
                                .font_medium()
                                .text_color(Color::hex(p.muted))
                                .truncate();
                        });
                }
            });
            ui.row().w_fill().h(1).bg(Color::hex(p.line_soft));

            if let Some(message) = status {
                ui.column().fill().center().gap(10).children(|ui| {
                    empty_state_emblem(ui, p, IconName::History);
                    ui.text(message)
                        .text_size(14)
                        .font_medium()
                        .text_color(Color::hex(p.muted));
                });
            } else if let Some(idx) = selected_idx {
                let detail = self
                    .history_panel
                    .as_ref()
                    .and_then(|p| p.entries.as_ref())
                    .and_then(|r| r.as_ref().ok())
                    .and_then(|rows| rows.get(idx))
                    .map(|e| (e.source.clone(), e.result.clone()));
                if let Some((src, res)) = detail {
                    let (detail_resp, detail_box) =
                        ui.column().fill().children_with_response(|ui| {
                            let (_, resp) = ui.scroll().fill().children_with_response(|ui| {
                                ui.column().w_fill().p(18).gap(16).children(|ui| {
                                    for (label, tag, tip, content) in [
                                        ("原文", "history-source", "复制原文", &src),
                                        ("结果", "history-result", "复制结果", &res),
                                    ] {
                                        let copied = self.is_copied(tag);
                                        ui.column()
                                            .w_fill()
                                            .rounded(12)
                                            .bg(Color::hex(p.source_bg))
                                            .border(1, Color::hex(p.line))
                                            .px(14)
                                            .py(11)
                                            .gap(8)
                                            .children(|ui| {
                                                ui.row().w_fill().children(|ui| {
                                                    ui.text(label)
                                                        .text_size(12)
                                                        .font_semibold()
                                                        .text_color(Color::hex(p.muted));
                                                    ui.spacer();
                                                    let cp = quiet_action_pill(
                                                        ui,
                                                        p,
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
                                                        Some(tip),
                                                    );
                                                    if cp.clicked() {
                                                        copy_req = Some((content.clone(), tag));
                                                    }
                                                });
                                                ui.text(content)
                                                    .text_size(14)
                                                    .line_height(24)
                                                    .text_color(Color::hex(p.ink))
                                                    .selectable()
                                                    .w_fill();
                                            });
                                    }
                                });
                            });
                            resp
                        });
                    if let Some(panel) = &mut self.history_panel
                        && panel.reset_detail_scroll
                    {
                        panel.reset_detail_scroll = false;
                        ui.set_scroll_offset(&detail_resp, 0.0);
                    }
                    self.record_rect("history-detail", detail_box.rect());
                }
            } else {
                ui.list(row_count).row_height(68.0).fill().show(|ui, row| {
                    let entry = self
                        .history_panel
                        .as_ref()
                        .and_then(|p| p.entries.as_ref())
                        .and_then(|r| r.as_ref().ok())
                        .and_then(|rows| rows.get(row));
                    let Some(entry) = entry else {
                        return;
                    };
                    let preview = |text: &str| {
                        text.trim()
                            .chars()
                            .take(180)
                            .map(|c| if c.is_control() { ' ' } else { c })
                            .collect::<String>()
                    };
                    let src_preview = preview(&entry.source);
                    let res_preview = preview(&entry.result);
                    let last_used = entry.last_used.clone();

                    let (_, row_resp) = ui
                        .column()
                        .w_fill()
                        .h(68)
                        .hover(|s| s.bg(Color::hex(p.source_bg)))
                        .children_with_response(|ui| {
                            ui.row().w_fill().h(67).px(18).gap(12).children(|ui| {
                                ui.column().w_fill().gap(4).children(|ui| {
                                    ui.text(&src_preview)
                                        .text_size(13.5)
                                        .font_semibold()
                                        .text_color(Color::hex(p.ink))
                                        .truncate()
                                        .w_fill();
                                    ui.text(&res_preview)
                                        .text_size(13.0)
                                        .text_color(Color::hex(p.muted))
                                        .truncate()
                                        .w_fill();
                                });
                                ui.text(&last_used)
                                    .text_size(11.5)
                                    .font_medium()
                                    .text_color(Color::hex(p.faint));
                                ui.icon(IconName::ChevronRight)
                                    .size(14)
                                    .text_color(Color::hex(p.faint));
                            });
                            ui.row().w_fill().px(18).children(|ui| {
                                ui.row().w_fill().h(1).bg(Color::hex(p.line_soft));
                            });
                        });
                    if row_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    #[cfg(all(test, feature = "ui-tests"))]
                    self.record_rect(format!("history-row-{row}"), row_resp.rect());
                    if row_resp.clicked() {
                        select_row = Some(row);
                    }
                });
            }
        });

        if go_back {
            self.history_back();
        }
        if let Some(row) = select_row
            && let Some(panel) = &mut self.history_panel
        {
            panel.selected = Some(row);
            panel.reset_detail_scroll = true;
        }
        if let Some((text, tag)) = copy_req {
            self.copy(text, tag);
        }
    }

    fn render_settings_input(
        &mut self,
        ui: &mut Ui<'_>,
        kind: InputKind,
        placeholder: &str,
        masked: bool,
    ) -> bool {
        let p = self.palette();
        let focused = self.focused_input == Some(kind);
        let mut submitted = false;
        let (_, _) = ui
            .row()
            .w_fill()
            .h(40)
            .px(12)
            .rounded(9)
            .bg(Color::hex(p.surface))
            .border(
                1,
                if focused {
                    Color::hex(p.accent_ring).alpha(0.68)
                } else {
                    Color::hex(p.line)
                },
            )
            .when(focused, |r| {
                r.ring(3, Color::hex(p.accent_ring).alpha(0.13))
            })
            .shadow(
                if focused { 8 } else { 3 },
                if focused { 2 } else { 1 },
                Color::hex(p.ink).alpha(if focused { 0.055 } else { 0.025 }),
            )
            .children_with_response(|ui| {
                let value = match kind {
                    InputKind::KeyInput => &mut self.key_draft,
                    InputKind::UrlInput => &mut self.url_draft,
                    InputKind::TextModelInput => &mut self.text_model_draft,
                    InputKind::VisionModelInput => &mut self.vision_model_draft,
                    _ => unreachable!(),
                };
                let resp = ui
                    .text_input(value)
                    .placeholder(placeholder)
                    .unframed()
                    .w_fill()
                    .when(masked, |i| i.password())
                    .response();
                self.sync_focus(ui, kind, &resp);
                if resp.submitted() {
                    submitted = true;
                }
            });
        submitted
    }

    fn render_settings_view(&mut self, ui: &mut Ui<'_>) {
        let p = self.palette();
        let (win_w, _) = ui.window_size();
        let narrow = win_w < 500.0;
        let has_key = self.config.has_api_key();

        let mut do_save = false;
        let mut do_cancel = false;
        let mut toggle_key = false;

        ui.column().fill().bg(Color::hex(p.surface)).children(|ui| {
            ui.scroll().fill().children(|ui| {
                ui.column()
                    .w_fill()
                    .px(20)
                    .py(20)
                    .items_center()
                    .children(|ui| {
                        ui.column()
                            .w_fill()
                            .max_w(540)
                            .gap(14)
                            .pb(8)
                            .children(|ui| {
                                // Clean editorial settings header
                                ui.row().w_fill().gap(12).children(|ui| {
                                    ui.row()
                                        .center()
                                        .size(40, 40)
                                        .rounded(12)
                                        .bg(Color::hex(p.surface))
                                        .border(1, Color::hex(p.line))
                                        .shadow(10, 3, Color::hex(p.ink).alpha(0.06))
                                        .children(|ui| {
                                            ui.icon(IconName::Settings)
                                                .size(18)
                                                .text_color(Color::hex(p.ink));
                                        });
                                    ui.column().w_fill().gap(2).children(|ui| {
                                        ui.text("连接你的 AI 模型")
                                            .text_size(19)
                                            .line_height(25)
                                            .font_bold()
                                            .text_color(Color::hex(p.ink));
                                        ui.text(
                                            "支持 OpenAI 兼容接口 · 配置存于本机 · 环境变量优先",
                                        )
                                        .text_size(12.5)
                                        .line_height(19)
                                        .font_medium()
                                        .text_color(Color::hex(p.muted));
                                    });
                                });

                                // Card 1: API connection
                                ui.column()
                                    .w_fill()
                                    .p(16)
                                    .gap(13)
                                    .rounded(14)
                                    .bg(Color::hex(p.source_bg))
                                    .border(1, Color::hex(p.line))
                                    .children(|ui| {
                                        ui.column().w_fill().gap(6).children(|ui| {
                                            ui.row().gap(6).children(|ui| {
                                                ui.icon(IconName::Key)
                                                    .size(14.5)
                                                    .text_color(Color::hex(p.muted));
                                                ui.text("API Key")
                                                    .text_size(13)
                                                    .font_semibold()
                                                    .text_color(Color::hex(p.ink_soft));
                                            });
                                            ui.row().w_fill().gap(8).children(|ui| {
                                                ui.column().w_fill().children(|ui| {
                                                    if self.render_settings_input(
                                                        ui,
                                                        InputKind::KeyInput,
                                                        "sk-…",
                                                        !self.show_key,
                                                    ) {
                                                        do_save = true;
                                                    }
                                                });
                                                let (_, rev_resp) = ui
                                                    .row()
                                                    .center()
                                                    .gap(5)
                                                    .h(40)
                                                    .px(11)
                                                    .rounded(9)
                                                    .bg(Color::hex(p.surface))
                                                    .border(1, Color::hex(p.line))
                                                    .shadow(3, 1, Color::hex(p.ink).alpha(0.03))
                                                    .hover(|s| {
                                                        s.bg(Color::hex(p.canvas))
                                                            .border(1, Color::hex(p.line_strong))
                                                    })
                                                    .children_with_response(|ui| {
                                                        ui.icon(if self.show_key {
                                                            IconName::EyeOff
                                                        } else {
                                                            IconName::Eye
                                                        })
                                                        .size(14.5)
                                                        .text_color(Color::hex(p.ink_soft));
                                                        ui.text(if self.show_key {
                                                            "隐藏"
                                                        } else {
                                                            "显示"
                                                        })
                                                        .text_size(12.5)
                                                        .font_medium()
                                                        .text_color(Color::hex(p.ink_soft));
                                                    });
                                                if rev_resp.hovered() {
                                                    ui.set_cursor(CursorIcon::Pointer);
                                                }
                                                self.record_rect("reveal-key", rev_resp.rect());
                                                if rev_resp.clicked() {
                                                    toggle_key = true;
                                                }
                                            });
                                        });

                                        ui.column().w_fill().gap(6).children(|ui| {
                                            ui.row().gap(6).children(|ui| {
                                                ui.icon(IconName::Globe)
                                                    .size(14.5)
                                                    .text_color(Color::hex(p.muted));
                                                ui.text("API 地址")
                                                    .text_size(13)
                                                    .font_semibold()
                                                    .text_color(Color::hex(p.ink_soft));
                                            });
                                            if self.render_settings_input(
                                                ui,
                                                InputKind::UrlInput,
                                                "https://api.deepseek.com/chat/completions",
                                                false,
                                            ) {
                                                do_save = true;
                                            }
                                            ui.text("填写完整的 chat/completions 接口地址")
                                                .text_size(12.0)
                                                .font_medium()
                                                .text_color(Color::hex(p.faint));
                                        });
                                    });

                                // Card 2: Models
                                let models_box = ui
                                    .container(if narrow {
                                        cpui::Style::column()
                                    } else {
                                        cpui::Style::row()
                                    })
                                    .w_fill()
                                    .p(16)
                                    .gap(12)
                                    .rounded(14)
                                    .bg(Color::hex(p.source_bg))
                                    .border(1, Color::hex(p.line));
                                models_box.children(|ui| {
                                    ui.column().w_fill().gap(6).children(|ui| {
                                        ui.row().gap(6).children(|ui| {
                                            ui.icon(IconName::Type)
                                                .size(14.5)
                                                .text_color(Color::hex(p.muted));
                                            ui.text("文本模型")
                                                .text_size(13)
                                                .font_semibold()
                                                .text_color(Color::hex(p.ink_soft));
                                        });
                                        if self.render_settings_input(
                                            ui,
                                            InputKind::TextModelInput,
                                            "deepseek-flash",
                                            false,
                                        ) {
                                            do_save = true;
                                        }
                                    });
                                    ui.column().w_fill().gap(6).children(|ui| {
                                        ui.row().gap(6).children(|ui| {
                                            ui.icon(IconName::Image)
                                                .size(14.5)
                                                .text_color(Color::hex(p.muted));
                                            ui.text("视觉模型")
                                                .text_size(13)
                                                .font_semibold()
                                                .text_color(Color::hex(p.ink_soft));
                                        });
                                        if self.render_settings_input(
                                            ui,
                                            InputKind::VisionModelInput,
                                            "deepseek-flash",
                                            false,
                                        ) {
                                            do_save = true;
                                        }
                                    });
                                });
                            });
                    });
            });

            // Pinned pure white action bar
            ui.row().w_fill().h(1).bg(Color::hex(p.line_soft));
            ui.row()
                .w_fill()
                .justify_end()
                .gap(8)
                .px(20)
                .py(11)
                .bg(Color::hex(p.chrome))
                .children(|ui| {
                    if has_key {
                        let cancel_resp =
                            elevated_white_pill(ui, p, IconName::Close, "取消", false, None, None);
                        if cancel_resp.clicked() {
                            do_cancel = true;
                        }
                    }
                    let save_resp =
                        primary_pill_btn(ui, p, IconName::Check, "保存并继续", false, None);
                    self.record_rect("settings-save", save_resp.rect());
                    if save_resp.clicked() {
                        do_save = true;
                    }
                });
        });

        if toggle_key {
            self.show_key = !self.show_key;
        }
        if do_cancel {
            self.show_settings = false;
            self.focus_page();
        } else if do_save {
            self.save_settings();
        }
    }

    fn handle_shortcuts(&mut self, ui: &mut Ui<'_>, handled_enter: bool) {
        if self.pending_upload.is_some() || self.history_panel.is_some() {
            return;
        }

        // Escape priority order
        if !self.capturing && ui.key_pressed(Key::Escape) {
            if self.pages[index(self.tab)].state.loading {
                self.stop();
            } else if self.editing_message.is_some() {
                self.editing_message = None;
                self.request_focus(FocusTarget::Clear);
                ui.clear_focus();
            } else if self.editing_source {
                self.editing_source = false;
                self.request_focus(FocusTarget::Clear);
                ui.clear_focus();
            } else if self.show_help {
                self.show_help = false;
            } else if self.show_settings && self.config.has_api_key() {
                self.show_settings = false;
                self.focus_page();
            } else if self.any_input_focused() {
                self.request_focus(FocusTarget::Clear);
                ui.clear_focus();
            } else {
                ui.quit();
            }
            return;
        }

        if self.any_input_focused() {
            return;
        }

        // Enter outside inputs sends on Chat / Vision
        if !handled_enter
            && !self.show_settings
            && matches!(self.tab, Tab::Chat | Tab::Vision)
            && !self.editing_source
            && self.editing_message.is_none()
            && has_plain_enter(ui)
            && ui.key_pressed(Key::Enter)
        {
            self.send();
            return;
        }

        // Single-letter navigation & commands (only with no modifiers and no focused text input)
        if ui.shortcut_pressed(Shortcut::new('s')) {
            self.switch_tab(Tab::Translate);
        } else if ui.shortcut_pressed(Shortcut::new('w')) {
            self.switch_tab(Tab::Explain);
        } else if ui.shortcut_pressed(Shortcut::new('c')) {
            self.switch_tab(Tab::Chat);
        } else if ui.shortcut_pressed(Shortcut::new('v')) {
            self.switch_tab(Tab::Vision);
        } else if ui.shortcut_pressed(Shortcut::new('e')) {
            self.edit_source();
        } else if ui.shortcut_pressed(Shortcut::new('r')) {
            self.commit_model();
            self.start_current(true);
        } else if ui.shortcut_pressed(Shortcut::new('y')) {
            let s = self.pages[index(self.tab)].state.result.clone();
            if !s.is_empty() {
                self.copy(s, "result");
            }
        } else if ui.shortcut_pressed(Shortcut::new('f')) {
            self.search();
        } else if ui.shortcut_pressed(Shortcut::new('p')) {
            self.pin();
        } else if ui.shortcut_pressed(Shortcut::new('t')) {
            self.toggle_thinking();
        } else if matches!(self.tab, Tab::Chat | Tab::Vision)
            && ui.shortcut_pressed(Shortcut::new('x'))
        {
            let p = &mut self.pages[index(self.tab)];
            p.state.include_context = !p.state.include_context;
        }
    }
}

impl App for PopTranslate {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // Store the waker once so Tokio tasks can trigger redraws.
        if let Ok(mut guard) = self.waker.lock()
            && guard.is_none()
        {
            *guard = Some(ui.waker());
        }

        self.bootstrap_if_needed();
        self.drain_messages();

        // Any pointer or keyboard activity refreshes inactivity timer.
        let inp = ui.input();
        if inp.pressed
            || inp.released
            || inp.secondary
            || inp.scroll != 0.0
            || !inp.keys.is_empty()
            || !inp.shortcuts.is_empty()
            || !inp.text.is_empty()
        {
            self.touch();
        }

        self.process_timers(ui);

        if let Some(on_top) = self.pending_always_on_top.take() {
            ui.set_always_on_top(on_top);
        }
        if std::mem::take(&mut self.pending_minimize_window) {
            ui.minimize_window();
        }
        if std::mem::take(&mut self.pending_focus_window) {
            ui.focus_window();
        }
        if self.pending_focus == Some(FocusTarget::Clear) {
            self.pending_focus = None;
            self.focused_input = None;
            ui.clear_focus();
        }

        // Handle modal upload confirmation keys BEFORE any widgets see them.
        if self.pending_upload.is_some() {
            if ui.take_key(Key::Escape) {
                self.cancel_upload();
            } else if has_plain_enter(ui) && ui.take_key(Key::Enter) {
                self.confirm_upload();
            }
        } else if self.history_panel.is_some() && ui.take_key(Key::Escape) {
            self.history_back();
        }

        let p = self.palette();
        let modal_open = self.pending_upload.is_some();
        let mut handled_enter = false;

        ui.column()
            .fill()
            .bg(Color::hex(p.surface))
            .text_color(Color::hex(p.ink))
            .disabled(modal_open)
            .children(|ui| {
                self.render_header(ui);
                self.render_help_drawer(ui);

                if self.history_panel.is_some() {
                    self.render_history_view(ui);
                } else if self.show_settings {
                    self.render_settings_view(ui);
                } else if self.editing_source {
                    self.render_source_edit_view(ui);
                } else {
                    if matches!(self.tab, Tab::Translate | Tab::Explain) {
                        self.render_source_block(ui);
                        self.render_result_view(ui);
                    }
                    if self.tab == Tab::Vision {
                        self.render_attachment(ui);
                    }
                    if matches!(self.tab, Tab::Chat | Tab::Vision) {
                        self.render_conversation(ui);
                    }
                    handled_enter = self.render_footer(ui);
                }
            });

        self.render_notice_overlay(ui);
        self.render_upload_confirmation(ui);
        self.handle_shortcuts(ui, handled_enter);

        // If a state transition requested focus on a widget not yet built in this pass,
        // request another pass/frame so focus settles immediately.
        if self.pending_focus.is_some() {
            ui.request_repaint();
        }
    }
}

// ── Entrypoint & Font Resolution ────────────────────────────────────────────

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
                    size.is_ok_and(|size| size.is_finite() && size > 0.0)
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

fn build_font_set(ui_font: Option<String>, mono_font: Option<String>) -> FontSet {
    let mut fonts = FontSet::default();
    fonts.cjk_language = Some("zh-CN".into());
    if let Some(fam) = ui_font {
        fonts.ui.push(FontSpec::Name(fam));
    }
    if let Some(fam) = mono_font {
        fonts.mono.push(FontSpec::Name(fam));
    }
    fonts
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
    let fonts = build_font_set(system_font, mono_font);
    let options = Options::new("Pop Translate")
        .size(680, 600)
        .min_size(400, 300)
        .centered()
        .decorations(false)
        .app_id("com.translate.popup")
        .appearance(Appearance::Light)
        .theme(white_cpui_theme())
        .fonts(fonts);
    let app = PopTranslate::new(
        config,
        directory,
        service,
        runtime,
        source,
        tab,
        screenshot,
        initial_request,
    );
    tracing::debug!(
        elapsed_ms = startup.elapsed().as_millis(),
        "startup: launching CPUI window"
    );
    cpui::run(options, app).map_err(|e| anyhow::anyhow!("创建窗口失败：{e}"))?;
    Ok(())
}

// ── Headless UI & Asset Tests ───────────────────────────────────────────────

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen};

    struct TestDriver {
        target: Offscreen,
        ctx: Context,
        app: PopTranslate,
        rt: tokio::runtime::Runtime,
        dir: tempfile::TempDir,
    }

    impl TestDriver {
        fn new(width: f32, height: f32) -> Self {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let handle = rt.handle().clone();
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().to_owned();
            let config = Config {
                api_key: "test-not-a-real-key".into(),
                api_url: "http://127.0.0.1:1".into(),
                ..Config::default()
            };
            let mut theme = white_cpui_theme();
            theme.motion = 0.0;
            let app = PopTranslate::new(
                config,
                path,
                Service { history: None },
                handle,
                String::new(),
                Tab::Translate,
                None,
                None,
            );
            let target = Offscreen::new(width, height, 1.0).unwrap();
            let ctx = Context::new(theme);
            let mut driver = Self {
                target,
                ctx,
                app,
                rt,
                dir,
            };
            driver.frames(2);
            driver
        }

        fn frame(&mut self) -> cpui::FrameOutput {
            let out = self.ctx.frame(&mut self.target, &mut self.app);
            // Keep motion disabled even after runtime theme switches in tests.
            let mut theme = *self.ctx.theme();
            if theme.motion != 0.0 {
                theme.motion = 0.0;
                self.ctx.set_theme(theme);
            }
            out
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.frame();
            }
        }

        fn bounds(&self, key: &str) -> Rect {
            *self
                .app
                .test_rects
                .get(key)
                .unwrap_or_else(|| panic!("missing test rect {key:?}"))
        }

        fn click(&mut self, key: &str) {
            let rect = self.bounds(key);
            let pos = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            self.ctx.input.pointer = Some(pos);
            self.ctx.input.pressed = true;
            self.ctx.input.down = true;
            self.frame();
            self.ctx.input.released = true;
            self.ctx.input.down = false;
            self.frame();
            self.frame();
        }

        fn press_key(&mut self, key: Key) {
            self.ctx.input.shortcuts.push(Shortcut::new(key));
            self.ctx.input.push_key(key);
            self.frame();
            self.frame();
        }

        fn press_shift_enter(&mut self) {
            self.ctx.input.shift = true;
            self.ctx
                .input
                .shortcuts
                .push(Shortcut::new(Key::Enter).shift());
            self.ctx.input.push_key(Key::Enter);
            self.frame();
            self.ctx.input.shift = false;
            self.frame();
        }

        fn press_command_enter(&mut self) {
            self.ctx.input.command = true;
            self.ctx.input.shortcuts.push(Shortcut::command(Key::Enter));
            self.ctx.input.push_key(Key::Enter);
            self.frame();
            self.ctx.input.command = false;
            self.frame();
        }

        fn press_char(&mut self, c: char) {
            self.ctx.input.shortcuts.push(Shortcut::new(c));
            self.ctx.input.text.push(c);
            self.frame();
            self.frame();
        }

        fn input_text(&mut self, text: &str) {
            self.ctx.input.text.push_str(text);
            self.frame();
            self.frame();
        }

        fn set_scroll(&mut self, page: usize, offset: f32) {
            self.app.test_scroll_requests[page] = Some(offset);
            self.frames(2);
        }

        fn pump_async(&mut self) {
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(10));
                self.frame();
                if self
                    .app
                    .history_panel
                    .as_ref()
                    .is_none_or(|p| p.entries.is_some())
                {
                    break;
                }
            }
            self.frames(2);
        }
    }

    #[test]
    fn long_startup_text_waits_for_confirmation_and_escape_preserves_source() {
        let mut d = TestDriver::new(400.0, 300.0);
        d.app.source = "你".repeat(1001);
        assert!(
            start_initial_request(
                &d.app.config,
                &d.app.service,
                d.rt.handle(),
                &d.app.source,
                d.app.tab
            )
            .is_none()
        );
        d.app.ensure_result();
        assert_eq!(d.app.pending_upload.as_ref().unwrap().characters, 1001);
        assert!(d.app.pages[0].job.is_none());
        assert!(!d.app.pages[0].state.loading);

        d.frames(2);
        let card = d.bounds("upload-confirmation-card");
        assert!(card.x >= 0.0 && card.y >= 0.0);
        assert!(card.right() <= 400.0 && card.bottom() <= 300.0);

        d.click("tab-1");
        d.press_char('s');
        assert_eq!(d.app.tab, Tab::Translate);
        assert!(d.app.pending_upload.is_some());
        assert!(d.app.pages.iter().all(|page| page.job.is_none()));

        d.press_key(Key::Escape);
        assert!(d.app.pending_upload.is_none());
        assert_eq!(d.app.source, "你".repeat(1001));
        assert!(d.app.pages.iter().all(|page| page.job.is_none()));
    }

    #[test]
    fn long_text_confirmation_accepts_enter() {
        let mut d = TestDriver::new(400.0, 300.0);
        d.app.source = "你".repeat(1001);
        d.app.ensure_result();
        assert!(d.app.pending_upload.is_some());
        assert!(d.app.pages[0].job.is_none());

        d.frames(2);
        d.press_key(Key::Enter);
        assert!(d.app.pending_upload.is_none());
        assert!(d.app.pages[0].job.is_some());
        assert!(d.app.pages[0].state.loading);
    }

    #[test]
    fn exactly_one_thousand_characters_do_not_require_confirmation() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.source = "你".repeat(1000);
        d.app.ensure_result();
        assert!(d.app.pending_upload.is_none());
        assert!(d.app.pages[0].job.is_some());
    }

    #[test]
    fn long_chat_draft_is_retained_until_explicit_confirmation() {
        let mut d = TestDriver::new(400.0, 600.0);
        let input = "🌏".repeat(1001);
        d.app.switch_tab(Tab::Chat);
        d.app.composer_text = input.clone();
        d.app.send();
        assert!(d.app.pages[2].state.entries.is_empty());
        assert!(d.app.pages[2].job.is_none());
        assert_eq!(d.app.composer_text, input);

        d.frames(2);
        d.click("upload-cancel");
        assert!(d.app.pending_upload.is_none());
        assert_eq!(d.app.composer_text, input);
        assert!(d.app.pages[2].state.entries.is_empty());

        d.app.send();
        d.frames(2);
        d.click("upload-confirm");
        assert!(d.app.pending_upload.is_none());
        assert!(d.app.composer_text.is_empty());
        assert_eq!(d.app.pages[2].state.entries[0].content, input);
        assert!(d.app.pages[2].job.is_some());
    }

    #[test]
    fn cancelling_long_message_edit_and_replay_preserves_existing_replies() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.switch_tab(Tab::Chat);
        d.app.pages[2].state.entries = vec![
            Entry::user("你".repeat(1001)),
            Entry {
                role: "assistant".into(),
                content: "原来的回复".into(),
                ..Entry::default()
            },
        ];
        d.app.pages[2].sync_rows();
        d.app.regenerate();
        assert!(d.app.pending_upload.is_some());
        assert_eq!(d.app.pages[2].state.entries[1].content, "原来的回复");

        d.app.cancel_upload();
        d.app.edit_message(0);
        d.app.message_draft = "新".repeat(1001);
        d.app.apply_message();
        assert!(d.app.pending_upload.is_some());
        assert_eq!(d.app.pages[2].state.entries[0].content, "你".repeat(1001));
        assert_eq!(d.app.pages[2].state.entries[1].content, "原来的回复");

        d.frames(2);
        d.press_key(Key::Escape);
        assert!(d.app.pending_upload.is_none());
        assert_eq!(d.app.editing_message, Some((Tab::Chat, 0)));
        assert_eq!(d.app.message_draft, "新".repeat(1001));
        assert_eq!(d.app.pages[2].state.entries[1].content, "原来的回复");
        assert!(d.app.pages[2].job.is_none());
    }

    #[test]
    fn all_pages_fit_narrow_window_and_keep_footer_visible() {
        let mut d = TestDriver::new(400.0, 600.0);
        for (n, tab) in TABS.into_iter().enumerate() {
            d.click(&format!("tab-{n}"));
            let bounds = d.bounds("footer");
            assert!(bounds.y >= 0.0);
            assert!(
                bounds.bottom() <= 601.0,
                "footer clipped on {tab:?}: {bounds:?}"
            );
            assert!(bounds.w <= 400.5);
            assert_eq!(d.app.tab, tab);
        }
    }

    #[test]
    fn global_shortcuts_do_not_consume_input_text() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.press_char('c');
        d.input_text("你好，世界🌏");
        d.press_char('s');
        assert_eq!(d.app.tab, Tab::Chat);
        assert!(d.app.composer_text.contains("你好"));
    }

    #[test]
    fn setup_validation_and_password_masking() {
        let mut d = TestDriver::new(400.0, 600.0);
        d.app.show_settings = true;
        d.app.key_draft.clear();
        d.frames(2);
        d.click("settings-save");
        assert!(d.app.show_settings);
        assert!(d.app.notice.as_deref().unwrap().contains("API Key"));
        d.click("reveal-key");
        assert!(d.app.show_key);
    }

    #[test]
    fn long_markdown_scrolls_without_displacing_footer() {
        let mut d = TestDriver::new(400.0, 600.0);
        let text = "# 标题\n\n正文 **加粗** 与中文换行。\n\n```rust\nfn example() { println!(\"long code line\"); }\n```\n\n"
            .repeat(35);
        d.app.tab = Tab::Explain;
        d.app.source = "原文".repeat(100);
        d.app.pages[1].state.result = text.clone();
        d.app.pages[1].body.sync(&text);
        d.frames(3);
        let footer = d.bounds("footer");
        assert!(footer.bottom() <= 601.0);
        assert!(d.bounds("result-scroll-1").h > 100.0);
    }

    #[test]
    fn source_edit_and_cancel_restore_reading_view() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.click("edit-source");
        assert!(d.app.editing_source);
        d.press_key(Key::Escape);
        assert!(!d.app.editing_source);
        assert!(d.app.source.is_empty());
    }

    #[test]
    fn stop_keeps_partial_reply_and_removes_empty_assistant() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.tab = Tab::Chat;
        d.app.pages[2]
            .state
            .entries
            .push(Entry::user("你好".into()));
        let id = d.app.pages[2].state.begin(true);
        d.app.pages[2].sync_rows();
        d.app.on_event(2, id, Event::Delta("部分回复".into()));
        d.frames(2);
        d.click("stop");
        assert!(!d.app.pages[2].state.loading);
        assert_eq!(d.app.pages[2].state.entries[1].content, "部分回复");
    }

    #[test]
    fn clear_button_removes_all_context_and_returns_empty_state() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.tab = Tab::Chat;
        d.app.pages[0].state.result = "old translation".into();
        d.app.pages[2].state.entries.push(Entry::user("hi".into()));
        d.app.pages[2].sync_rows();
        d.frames(2);
        d.click("clear-chat");
        assert!(
            d.app
                .pages
                .iter()
                .all(|p| p.state.entries.is_empty() && p.state.result.is_empty())
        );
        assert!(!d.app.pages[2].state.include_context);
    }

    #[test]
    fn help_opens_and_closes_with_escape() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.click("help");
        assert!(d.app.show_help);
        d.press_key(Key::Escape);
        assert!(!d.app.show_help);
    }

    #[test]
    fn history_opens_a_cached_record_and_returns_to_the_active_page() {
        let mut d = TestDriver::new(400.0, 300.0);
        let history = History::open(d.dir.path()).unwrap();
        history
            .save("Archived source", "历史译文", "test-model", "translate:v2")
            .unwrap();
        d.app.service.history = Some(Arc::new(history));
        d.app.source = "Current source".into();
        d.app.pages[0].state.begin(false);
        d.frames(2);
        assert!(d.bounds("close").right() <= 400.5);

        d.click("history");
        d.pump_async();
        assert!(d.bounds("history-row-0").w >= 398.0);
        d.click("history-row-0");
        assert!(d.bounds("history-detail").h > 100.0);
        d.press_key(Key::Escape);
        assert!(d.bounds("history-row-0").h > 0.0);
        d.press_key(Key::Escape);
        assert!(d.app.history_panel.is_none());
        assert_eq!(d.app.source, "Current source");
        assert!(d.app.pages[0].state.loading);
    }

    #[test]
    fn model_enter_commits_without_sending_chat_draft() {
        let mut d = TestDriver::new(400.0, 600.0);
        d.app.switch_tab(Tab::Chat);
        d.app.composer_text = "保留草稿".into();
        d.app.model_draft = "custom-model".into();
        d.app
            .request_focus(FocusTarget::Input(InputKind::ModelInput));
        d.frames(2);
        d.press_key(Key::Enter);
        assert_eq!(d.app.pages[2].state.model, "custom-model");
        assert_eq!(d.app.composer_text, "保留草稿");
        assert!(d.app.pages[2].state.entries.is_empty());
    }

    #[test]
    fn switching_tabs_applies_nonempty_source_draft() {
        let mut d = TestDriver::new(400.0, 600.0);
        d.click("edit-source");
        d.app.source_draft = "新的原文".into();
        d.frames(2);
        d.click("tab-2");
        assert_eq!(d.app.source, "新的原文");
        assert!(!d.app.editing_source);
    }

    #[test]
    fn shift_enter_inserts_a_newline_without_submitting() {
        let mut d = TestDriver::new(400.0, 600.0);
        d.press_char('c');
        d.input_text("第一行");
        d.press_shift_enter();
        d.input_text("第二行");
        assert_eq!(d.app.composer_text, "第一行\n第二行");
        assert!(d.app.pages[2].state.entries.is_empty());
    }

    #[test]
    fn short_vision_window_keeps_composer_controls_visible() {
        let mut d = TestDriver::new(400.0, 300.0);
        d.app.switch_tab(Tab::Vision);
        let shot = Screenshot::existing(PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/screenshot_v3.png"
        )))
        .unwrap();
        let bitmap = screenshot_preview::decode_bitmap(&shot.path).unwrap();
        d.app.preview_bitmap = Some((shot.path.clone(), bitmap));
        d.app.screenshot = Some(shot);
        d.app.preview = true;
        d.app.composer_text = "一行\n".repeat(10);
        d.frames(3);
        let footer = d.bounds("footer");
        assert!(footer.y >= 0.0);
        assert!(
            footer.bottom() <= 301.0,
            "footer outside small viewport: {footer:?}"
        );
    }

    #[test]
    fn header_icon_assets_are_available() {
        for icon in [
            IconName::Type,
            IconName::FileText,
            IconName::MessageCircle,
            IconName::Image,
            IconName::Sparkle,
            IconName::Lightbulb,
            IconName::Copy,
            IconName::Check,
            IconName::Search,
            IconName::Edit,
            IconName::Refresh,
            IconName::Send,
            IconName::Stop,
            IconName::Eraser,
            IconName::Link,
            IconName::Code,
            IconName::Pin,
            IconName::History,
            IconName::ArrowLeft,
            IconName::Settings,
            IconName::Keyboard,
            IconName::Close,
            IconName::ChevronDown,
            IconName::ChevronUp,
            IconName::ChevronRight,
            IconName::Eye,
            IconName::EyeOff,
            IconName::Camera,
            IconName::Cpu,
            IconName::Key,
            IconName::Globe,
            IconName::Alert,
            IconName::Info,
            IconName::ArrowLeftRight,
        ] {
            assert!(IconName::ALL.contains(&icon), "missing icon {icon:?}");
        }
    }

    #[test]
    fn shortcuts_respect_focus_before_the_next_render() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.switch_tab(Tab::Chat);
        assert!(d.app.any_input_focused());
        d.press_char('s');
        assert_eq!(d.app.tab, Tab::Chat);
    }

    #[test]
    fn short_translation_window_keeps_a_full_output_line_visible() {
        let mut d = TestDriver::new(400.0, 300.0);
        d.app.source = "A long source sentence that wraps over several lines. ".repeat(8);
        d.app.pages[0].state.result = "译文应当保留完整的一行阅读空间。".repeat(5);
        d.frames(3);
        let reading_area = d.bounds("result-scroll-0");
        assert!(
            reading_area.h >= TRANSLATION_LINE_HEIGHT + 26.0,
            "output line and vertical padding do not fit: {reading_area:?}"
        );
        assert!(d.bounds("footer").bottom() <= 301.0);
    }

    #[test]
    fn source_expansion_uses_wrapped_height_and_preserves_footer() {
        let mut d = TestDriver::new(400.0, 300.0);
        d.app.source = "中".repeat(200);
        d.frames(3);
        assert!(d.app.source_overflow);
        d.click("expand-source");
        assert!(d.bounds("source-preview").h <= 76.0);
        assert!(d.bounds("footer").bottom() <= 301.0);
    }

    #[test]
    fn streaming_stays_at_start_when_content_outgrows_viewport() {
        let mut d = TestDriver::new(400.0, 600.0);
        for i in 0..4 {
            d.app.tab = TABS[i];
            let generation = d.app.pages[i].state.begin(i >= 2);
            d.app.pages[i].sync_rows();
            d.app
                .on_event(i, generation, Event::Delta("回复开头。\n\n".into()));
            d.frames(2);
            d.app.on_event(
                i,
                generation,
                Event::Delta("后续段落内容。\n\n".repeat(100)),
            );
            d.frames(3);
            assert!(d.app.test_scroll_max[i] > 200.0, "page {i}");
            assert_eq!(d.app.test_scroll_offsets[i], 0.0, "page {i}");
        }
    }

    #[test]
    fn streaming_preserves_manual_scroll_even_near_the_bottom() {
        let mut d = TestDriver::new(400.0, 600.0);
        for i in 0..4 {
            d.app.tab = TABS[i];
            let generation = d.app.pages[i].state.begin(i >= 2);
            d.app.pages[i].sync_rows();
            d.app
                .on_event(i, generation, Event::Delta("段落内容。\n\n".repeat(100)));
            d.frames(3);
            let chosen_offset = (d.app.test_scroll_max[i] - 20.0).max(0.0);
            assert!(
                chosen_offset > 200.0,
                "page {i}: max={}",
                d.app.test_scroll_max[i]
            );
            d.set_scroll(i, chosen_offset);
            d.app
                .on_event(i, generation, Event::Delta("更多段落内容。\n\n".repeat(10)));
            d.frames(3);
            assert!(
                (d.app.test_scroll_offsets[i] - chosen_offset).abs() < 1.0,
                "page {i}: got {}, expected {chosen_offset}",
                d.app.test_scroll_offsets[i]
            );
        }
    }

    #[test]
    fn new_results_reset_to_start_and_chat_replies_scroll_into_view_once() {
        let mut d = TestDriver::new(400.0, 600.0);
        for i in 0..4 {
            d.app.tab = TABS[i];
            let id = d.app.pages[i].state.begin(i >= 2);
            d.app.pages[i].sync_rows();
            d.app
                .on_event(i, id, Event::Delta("之前的回复。\n\n".repeat(100)));
            d.app.on_event(i, id, Event::Done);
            d.frames(3);

            d.set_scroll(i, 120.0);
            let mut request = d.app.request(TABS[i]);
            request.input = "新的问题".into();
            let action = if i >= 2 {
                RequestAction::Send
            } else {
                RequestAction::None
            };
            d.app.launch_request(request, action, None);
            // Drive deterministic events instead of the loopback transport.
            if let Some(f) = d.app.pages[i].forward.take() {
                f.abort();
            }
            d.app.pages[i].job.take().unwrap().abort();
            let id = d.app.pages[i].state.request_id;
            // A fast response can already overflow before its first frame.
            d.app
                .on_event(i, id, Event::Delta("新回复的开头。\n\n".repeat(100)));
            d.frames(4);

            let start_offset = d.app.test_scroll_offsets[i];
            if i < 2 {
                assert_eq!(start_offset, 0.0, "page {i}");
            } else {
                assert!(start_offset > 200.0, "page {i}: offset={start_offset}");
                assert!(
                    start_offset < d.app.test_scroll_max[i] - 200.0,
                    "page {i}: new reply scrolled to its end ({start_offset} vs max {})",
                    d.app.test_scroll_max[i]
                );
                assert!(d.app.pages[i].pending_reply_scroll.is_none());
                let reply = d.bounds("message-2");
                let viewport = d.bounds(&format!("chat-scroll-{i}"));
                assert!(
                    reply.y >= viewport.y && reply.y + BODY_LINE_HEIGHT <= viewport.bottom(),
                    "page {i}: reply {reply:?}, viewport {viewport:?}"
                );
            }

            d.app
                .on_event(i, id, Event::Delta("后续生成内容。\n\n".repeat(10)));
            d.app.on_event(i, id, Event::Done);
            d.frames(3);
            assert!(
                (d.app.test_scroll_offsets[i] - start_offset).abs() < 1.0,
                "page {i}: scroll moved during streaming ({} vs {start_offset})",
                d.app.test_scroll_offsets[i]
            );
        }
    }

    #[test]
    fn streaming_preserves_scroll_when_reading_earlier_content() {
        let mut d = TestDriver::new(400.0, 600.0);
        d.app.tab = Tab::Explain;
        let generation = d.app.pages[1].state.begin(false);
        d.app
            .on_event(1, generation, Event::Delta("段落内容。\n\n".repeat(100)));
        d.frames(3);
        d.set_scroll(1, 120.0);
        d.app
            .on_event(1, generation, Event::Delta("更多内容。".into()));
        d.frames(3);
        assert!((d.app.test_scroll_offsets[1] - 120.0).abs() < 1.0);
    }

    #[test]
    fn chat_and_vision_keep_separate_composer_drafts() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.switch_tab(Tab::Chat);
        d.app.composer_text = "对话草稿".into();
        d.app.switch_tab(Tab::Vision);
        assert!(d.app.composer_text.is_empty());
        d.app.composer_text = "截图草稿".into();
        d.app.switch_tab(Tab::Chat);
        assert_eq!(d.app.composer_text, "对话草稿");
        d.app.switch_tab(Tab::Vision);
        assert_eq!(d.app.composer_text, "截图草稿");
    }

    #[test]
    fn closing_settings_restores_page_focus_and_shortcuts() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.click("settings");
        d.press_key(Key::Escape);
        d.press_char('c');
        assert!(!d.app.show_settings);
        assert_eq!(d.app.tab, Tab::Chat);
    }

    #[test]
    fn floating_notice_does_not_shift_footer_or_scroll_layout() {
        let mut d = TestDriver::new(680.0, 600.0);
        let before_footer = d.bounds("footer");
        d.app
            .show_notice("已复制到剪贴板", NoticeKind::Success, None);
        d.frames(2);
        let after_footer = d.bounds("footer");
        assert_eq!(before_footer, after_footer);
    }

    #[test]
    fn thinking_panel_toggles_and_measures_tab_pills() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.source = "hello".into();
        let id = d.app.pages[0].state.begin(false);
        d.app.on_event(0, id, Event::Reasoning("推理步骤".into()));
        d.app.on_event(0, id, Event::Delta("你好".into()));
        d.app.on_event(0, id, Event::Done);
        d.frames(3);
        d.click("result-reasoning-0");
        assert!(d.app.pages[0].reason_expanded);
        assert!(d.app.tab_rects.is_some());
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

    #[test]
    fn white_studio_theme_preserves_existing_config_theme_field() {
        let mut d = TestDriver::new(680.0, 600.0);
        d.app.config.theme = "aqua".into();
        d.app.show_settings = true;
        d.app.key_draft = "test-not-a-real-key".into();
        d.frames(2);
        d.click("settings-save");
        assert!(!d.app.show_settings);
        let saved = Config::load_with_env(d.dir.path(), &std::collections::HashMap::new());
        assert_eq!(saved.theme, "aqua");
        assert_eq!(d.app.palette().surface, 0xffffff);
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

    #[test]
    fn composer_enter_submits_and_ctrl_enter_applies_source_and_message_edits() {
        let mut d = TestDriver::new(680.0, 600.0);
        // Plain Enter in composer submits.
        d.press_char('c');
        d.input_text("什么是 CPUI？");
        d.press_key(Key::Enter);
        assert!(d.app.composer_text.is_empty());
        assert_eq!(d.app.pages[2].state.entries[0].content, "什么是 CPUI？");
        assert!(d.app.pages[2].job.is_some());
        d.app.pages[2].cancel();

        // Ctrl+Enter in message editor replays.
        d.app.edit_message(0);
        d.frames(2);
        d.app.message_draft = "更新后的问题".into();
        d.press_command_enter();
        assert!(d.app.editing_message.is_none());
        assert_eq!(d.app.pages[2].state.entries[0].content, "更新后的问题");
        assert!(d.app.pages[2].job.is_some());
        d.app.pages[2].cancel();

        // Ctrl+Enter in source editor applies source edit.
        d.app.switch_tab(Tab::Translate);
        d.frames(2);
        d.click("edit-source");
        d.app.source_draft = "Hello CPUI".into();
        d.press_command_enter();
        assert!(!d.app.editing_source);
        assert_eq!(d.app.source, "Hello CPUI");
        assert!(d.app.pages[0].job.is_some());
    }
}
