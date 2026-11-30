use crate::{
    api::Event,
    cli::Tab,
    config::Config,
    desktop::{self, Screenshot},
    history::History,
    screenshot_preview,
    service::{Request, RequestTask, Service},
    state::{Entry, PageState},
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable, Selectable, Sizable, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    text::{TextView, TextViewState},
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
const INK: u32 = 0x2b2435;
const MUTED: u32 = 0x6f687d;
const ACCENT: u32 = 0x6e4b95;
const LINE: u32 = 0xe9e4ef;
const CANVAS: u32 = 0xf7f4fa;
const SURFACE: u32 = 0xfefdff;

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
            job: None,
            receive: None,
            reason_expanded: false,
        }
    }
    fn cancel(&mut self) {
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

pub struct PopTranslate {
    config: Config,
    directory: PathBuf,
    service: Service,
    runtime: tokio::runtime::Handle,
    source: String,
    tab: Tab,
    pages: [Page; 4],
    thinking: bool,
    detailed: bool,
    vision_detailed: bool,
    source_expanded: bool,
    source_overflow: bool,
    editing_source: bool,
    editing_message: Option<(Tab, usize)>,
    show_settings: bool,
    show_help: bool,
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
    notice: Option<String>,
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
                .placeholder("继续提问… Enter 发送，Shift+Enter 换行")
                .auto_grow(2, 6)
                .submit_on_enter(true)
        });
        let source_editor = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(source.clone())
                .auto_grow(4, 12)
        });
        let message_editor = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8));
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
                .placeholder("API Key")
                .masked(true)
        });
        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.api_url.clone())
                .placeholder("API 地址")
        });
        let text_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.model.clone())
                .placeholder("文本模型")
        });
        let vision_model_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(config.vision_model.clone())
                .placeholder("视觉模型")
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
        let timer = cx.spawn(async move |weak, cx| {
            loop {
                smol::Timer::after(Duration::from_secs(1)).await;
                let ok = weak.update(cx, |this, cx| {
                    let busy = this.pages.iter().any(|p| p.state.loading) || this.capturing;
                    if !this.pinned
                        && !busy
                        && this.last_activity.elapsed() > Duration::from_secs(180)
                    {
                        cx.quit();
                    }
                    if busy {
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        });
        let this = Self {
            show_settings: !config.has_api_key(),
            config,
            directory,
            service,
            runtime,
            source,
            tab,
            pages,
            thinking: false,
            detailed: false,
            vision_detailed: false,
            source_expanded: false,
            source_overflow: false,
            editing_source: false,
            editing_message: None,
            show_help: false,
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
            notice: None,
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
    fn switch_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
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
        self.editing_source = false;
        self.editing_message = None;
        self.notice = None;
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
        self.touch();
        let i = index(r.tab);
        let conversation = i >= 2;
        self.pages[i].cancel();
        let id = self.pages[i].state.begin(conversation);
        self.pages[i].reason_expanded = self.thinking;
        self.pages[i].body.update(cx, |s, cx| s.set_text("", cx));
        self.pages[i].reason.update(cx, |s, cx| s.set_text("", cx));
        self.pages[i].sync_rows(cx);
        // A user-initiated send/replay starts at its new reply. Later chunks
        // preserve an upward scroll instead of forcing the reader back down.
        self.pages[i].scroll.scroll_to_bottom();
        let task =
            task.unwrap_or_else(|| self.service.start(self.config.clone(), r, &self.runtime));
        let rx = task.events();
        self.pages[i].job = Some(task);
        self.pages[i].receive = Some(cx.spawn(async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                let terminal = matches!(event, Event::Done | Event::Error(_));
                if weak
                    .update(cx, |this, cx| this.on_event(i, id, event, cx))
                    .is_err()
                    || terminal
                {
                    break;
                }
            }
        }));
        cx.notify();
    }
    fn on_event(&mut self, i: usize, id: u64, event: Event, cx: &mut Context<Self>) {
        let p = &mut self.pages[i];
        let offset = p.scroll.offset();
        let max = p.scroll.max_offset();
        let bottom = (-offset.y - max.y).abs() < px(48.);
        if !p.state.apply(id, &event) {
            return;
        }
        match &event {
            Event::Delta(s) => {
                p.body.update(cx, |v, cx| v.push_str(s, cx));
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
                p.job = None;
            }
            _ => {}
        }
        if bottom {
            p.scroll.scroll_to_bottom();
        } else {
            p.scroll.set_offset(offset);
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
            self.notice = Some("请先截图，再围绕截图提问".into());
            cx.notify();
            return;
        }
        let i = index(self.tab);
        self.pages[i].cancel();
        let mut r = self.request(self.tab);
        r.input = input.clone();
        r.history = self.pages[i].state.history();
        self.pages[i].state.entries.push(Entry::user(input));
        self.composer
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.start_request(r, cx);
    }
    fn regenerate(&mut self, cx: &mut Context<Self>) {
        let i = index(self.tab);
        if i < 2 {
            self.start_current(true, cx);
            return;
        }
        if let Some(u) = self.pages[i].state.last_user() {
            self.pages[i].cancel();
            if let Some((history, input)) = self.pages[i].state.replay_from(u, None) {
                self.pages[i].rows.truncate(u + 1);
                let mut r = self.request(self.tab);
                r.history = history;
                r.input = input;
                self.start_request(r, cx);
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
        self.touch();
        cx.notify();
    }
    fn apply_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.source_editor.read(cx).value().trim().to_owned();
        if s.is_empty() {
            self.notice = Some("请输入原文".into());
            cx.notify();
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
        self.pages[i].cancel();
        if let Some((history, input)) = self.pages[i].state.replay_from(n, Some(text)) {
            self.pages[i].rows.truncate(n);
            self.pages[i].sync_rows(cx);
            self.editing_message = None;
            self.focus.focus(window, cx);
            let mut r = self.request(tab);
            r.history = history;
            r.input = input;
            self.start_request(r, cx);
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
        self.notice = Some("已清空全部对话与上下文".into());
        self.touch();
        cx.notify();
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
    fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        self.touch();
        let job = self
            .runtime
            .spawn(async move { desktop::copy_text(&text).await });
        cx.spawn(async move |weak, cx| {
            let message = match job.await {
                Ok(Ok(())) => "已复制".into(),
                Ok(Err(e)) => e.to_string(),
                Err(_) => "复制已取消".into(),
            };
            let _ = weak.update(cx, |this, cx| {
                this.notice = Some(message);
                cx.notify();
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
                this.notice = Some(
                    if matches!(result, Ok(Ok(()))) {
                        if pinned {
                            "窗口已置顶"
                        } else {
                            "已取消置顶"
                        }
                    } else if pinned {
                        "窗口将保持打开；当前桌面未启用 KDE 置顶"
                    } else {
                        "已恢复自动关闭"
                    }
                    .into(),
                );
                cx.notify();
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
        self.notice = Some("请框选截图区域，Esc 取消".into());
        self.touch();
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
                            this.notice = None;
                            this.analyze_vision(cx);
                        }
                        Ok(None) => this.notice = Some("已取消截图".into()),
                        Err(e) => this.notice = Some(e.to_string()),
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
                self.notice = Some("配置已保存".into());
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
            }
            Err(e) => self.notice = Some(e.to_string()),
        }
        self.touch();
        cx.notify();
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
                    self.copy(s, cx);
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
}
impl Drop for PopTranslate {
    fn drop(&mut self) {
        if let Some(job) = self._capture_job.take() {
            job.abort();
        }
    }
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).small().ghost()
}
impl PopTranslate {
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(LINE))
            .bg(rgb(0xfbf9fd))
            .child(
                div()
                    .id("drag-handle")
                    .text_color(rgb(ACCENT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mr_2()
                    .cursor_move()
                    .child("译 · Pop")
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()),
            )
            .children(TABS.into_iter().enumerate().map(|(n, tab)| {
                button(("tab", n), tab.label())
                    .selected(self.tab == tab)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.switch_tab(tab, window, cx)),
                    )
            }))
            .child(div().flex_1())
            .child(
                Button::new("pin")
                    .icon(IconName::Pin)
                    .small()
                    .ghost()
                    .tooltip(if self.pinned {
                        "取消固定 (P)"
                    } else {
                        "固定窗口 (P)"
                    })
                    .selected(self.pinned)
                    .on_click(cx.listener(|this, _, _, cx| this.pin(cx))),
            )
            .child(
                Button::new("settings")
                    .icon(IconName::Settings)
                    .small()
                    .ghost()
                    .tooltip("设置")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.show_settings = !this.show_settings;
                        if this.show_settings {
                            this.key_input.update(cx, |s, cx| s.focus(window, cx));
                        } else {
                            this.focus_page(window, cx);
                        }
                        this.touch();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("help")
                    .icon(IconName::Keyboard)
                    .small()
                    .ghost()
                    .tooltip("快捷键")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_help = !this.show_help;
                        this.touch();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("close")
                    .icon(IconName::X)
                    .small()
                    .ghost()
                    .tooltip("关闭")
                    .on_click(|_, _, cx| cx.quit()),
            )
    }
    fn help(&self) -> impl IntoElement {
        div().px_4().py_2().bg(rgb(CANVAS)).text_sm().text_color(rgb(MUTED)).flex_shrink_0()
            .child("S 翻译 · W 解释 · C 对话 · V 识图 · E 编辑 · R 重新生成 · Y 复制 · F 搜索 · T 思考 · X 上下文 · P 固定 · Esc 停止/关闭\n输入框中禁用单字快捷键；Ctrl+Enter 应用编辑。3 分钟无操作自动关闭，固定后保持打开。")
    }
    fn source_block(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let measured_source = self.source.clone();
        let expanded_height = px((window.viewport_size().height.as_f32() * 0.25).min(140.));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_5()
            .py_3()
            .border_b_1()
            .border_color(rgb(0xf2eef6))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child("原文"),
                    )
                    .when(self.source_overflow || self.source_expanded, |d| {
                        d.child(
                            button(
                                "expand-source",
                                if self.source_expanded {
                                    "收起"
                                } else {
                                    "展开"
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.source_expanded = !this.source_expanded;
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        button("copy-source", "复制")
                            .disabled(self.source.is_empty())
                            .on_click(
                                cx.listener(|this, _, _, cx| this.copy(this.source.clone(), cx)),
                            ),
                    )
                    .child(
                        button("search-source", "搜索")
                            .disabled(self.source.is_empty())
                            .on_click(cx.listener(|this, _, _, _| this.search())),
                    )
                    .child(
                        button("edit-source", "编辑").on_click(
                            cx.listener(|this, _, window, cx| this.edit_source(window, cx)),
                        ),
                    ),
            )
            .child(
                div()
                    .on_children_prepainted(move |bounds, _, cx| {
                        let overflow = bounds.first().is_some_and(|b| b.size.height > px(63.5));
                        let _ = weak.update(cx, |this, cx| {
                            if this.source == measured_source && this.source_overflow != overflow {
                                this.source_overflow = overflow;
                                cx.notify();
                            }
                        });
                    })
                    .id("source-preview")
                    .test_support()
                    .text_sm()
                    .line_height(px(21.))
                    .text_color(rgb(MUTED))
                    .when(!self.source_expanded, |d| {
                        d.max_h(px(63.)).overflow_hidden()
                    })
                    .when(self.source_expanded, |d| {
                        d.max_h(expanded_height).overflow_y_scroll()
                    })
                    .child(if self.source.is_empty() {
                        "点击编辑输入原文".to_owned()
                    } else {
                        self.source.clone()
                    }),
            )
    }
    fn source_edit_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .child(div().text_color(rgb(MUTED)).text_sm().child("编辑原文"))
            .child(Textarea::new(&self.source_editor))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(button("cancel-edit", "取消").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.editing_source = false;
                            this.focus.focus(window, cx);
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::new("apply-source")
                            .label("应用并重新生成")
                            .primary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.apply_source(window, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Ctrl+Enter 应用 · Esc 取消"),
            )
    }
    fn result_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let i = index(self.tab);
        let p = &self.pages[i];
        div()
            .id(("result-scroll", i))
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&p.scroll)
            .p_5()
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when(!p.state.reasoning.is_empty(), |d| {
                        d.child(
                            div()
                                .border_l_2()
                                .border_color(rgb(0xc1b6ce))
                                .pl_3()
                                .child(
                                    button(
                                        "result-reasoning",
                                        if p.reason_expanded {
                                            "收起思考过程"
                                        } else {
                                            "展开思考过程"
                                        },
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.pages[i].reason_expanded =
                                                !this.pages[i].reason_expanded;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .when(p.reason_expanded, |d| {
                                    d.child(
                                        TextView::new(&p.reason)
                                            .selectable(true)
                                            .text_size(px(14.))
                                            .text_color(rgb(MUTED)),
                                    )
                                }),
                        )
                    })
                    .when(!p.state.result.is_empty(), |d| {
                        d.child(
                            div()
                                .w_full()
                                .text_size(px(18.))
                                .line_height(px(29.))
                                .when(i == 0, |d| {
                                    d.child(gpui_kit::base::SelectableText::new(
                                        "translation-text",
                                        p.state.result.clone(),
                                    ))
                                })
                                .when(i != 0, |d| {
                                    d.child(TextView::new(&p.body).selectable(true).w_full())
                                }),
                        )
                    })
                    .when(p.state.loading, |d| {
                        d.child(div().text_sm().text_color(rgb(ACCENT)).child(
                            if p.state.result.is_empty() {
                                if self.thinking {
                                    "正在思考…"
                                } else {
                                    "正在生成…"
                                }
                            } else {
                                "继续生成中…"
                            },
                        ))
                    })
                    .when(
                        !p.state.loading && p.state.result.is_empty() && p.state.error.is_none(),
                        |d| {
                            d.child(
                                div()
                                    .py_12()
                                    .text_color(rgb(MUTED))
                                    .child("输入或选中一段文字，开始翻译与解释。"),
                            )
                        },
                    )
                    .when_some(p.state.error.clone(), |d, e| {
                        d.child(
                            div()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0xfcf0f3))
                                .text_color(rgb(0xb4425a))
                                .child(e),
                        )
                    })
                    .when(!p.state.result.is_empty() && !p.state.loading, |d| {
                        d.child(div().flex().justify_end().child(
                            button("copy-result", "复制结果").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.copy(this.pages[i].state.result.clone(), cx)
                                },
                            )),
                        ))
                    }),
            )
    }
    fn attachment(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.screenshot.as_ref().map(|s| s.path.clone());
        div()
            .flex()
            .flex_col()
            .px_4()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .flex_shrink_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(path.clone(), |d, path| {
                        d.child(
                            div()
                                .id("attachment-preview")
                                .cursor_pointer()
                                .child(
                                    screenshot_preview::show(path)
                                        .w(px(48.))
                                        .h(px(34.))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.preview = !this.preview;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(div().flex_1().text_sm().text_color(rgb(MUTED)).child(
                        if path.is_some() {
                            "截图已附加 · 点击预览"
                        } else {
                            "截取屏幕区域，开始识图与追问"
                        },
                    ))
                    .child(
                        button(
                            "capture",
                            if self.capturing {
                                "截图中…"
                            } else if path.is_some() {
                                "重新截图"
                            } else {
                                "截图并分析"
                            },
                        )
                        .disabled(self.capturing)
                        .on_click(cx.listener(|this, _, window, cx| this.capture(window, cx))),
                    )
                    .when(path.is_some(), |d| {
                        d.child(button("remove-attachment", "移除").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.pages[3].clear(cx);
                                this.set_screenshot(None, window, cx);
                                this.preview = false;
                                cx.notify();
                            },
                        )))
                    }),
            )
            .when(self.preview, |d| {
                d.when_some(path, |d, p| {
                    d.child(
                        screenshot_preview::show(p)
                            .w_full()
                            .max_h(px(220.))
                            .object_fit(ObjectFit::Contain),
                    )
                })
            })
    }

    fn set_screenshot(&mut self, shot: Option<Screenshot>, window: &mut Window, cx: &mut App) {
        if let Some(previous) = self.screenshot.take() {
            screenshot_preview::release(&previous.path, window, cx);
        }
        self.screenshot = shot;
    }
    fn conversation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let i = index(self.tab);
        let p = &self.pages[i];
        let loading = p.state.loading;
        div()
            .id(("chat-scroll", i))
            .test_support()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&p.scroll)
            .px_5()
            .py_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .w_full()
                    .min_w_0()
                    .when(p.state.entries.is_empty(), |d| {
                        d.child(
                            div()
                                .py_10()
                                .text_color(rgb(MUTED))
                                .text_size(px(17.))
                                .child(if i == 3 {
                                    "截图发给视觉模型，分析文字、报错、代码或图表。"
                                } else {
                                    "围绕选中的内容提问，或开始一段新对话。"
                                }),
                        )
                    })
                    .children(p.state.entries.iter().zip(&p.rows).enumerate().map(
                        |(n, (entry, row))| {
                            let user = entry.role == "user";
                            let editing = self.editing_message == Some((self.tab, n));
                            div()
                                .id(("message", n))
                                .w_full()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(if user { ACCENT } else { MUTED }))
                                        .child(if user { "你" } else { "Pop Translate" }),
                                )
                                .when(editing, |d| {
                                    d.child(Textarea::new(&self.message_editor)).child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .child(button("message-edit-cancel", "取消").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.editing_message = None;
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(
                                                button("message-edit-save", "保存并重新生成")
                                                    .on_click(cx.listener(
                                                        |this, _, window, cx| {
                                                            this.apply_message(window, cx)
                                                        },
                                                    )),
                                            ),
                                    )
                                })
                                .when(!editing, |d| {
                                    d.when(!entry.reasoning.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .border_l_2()
                                                .border_color(rgb(0xc1b6ce))
                                                .pl_3()
                                                .child(
                                                    button(
                                                        ("reasoning", n),
                                                        if entry.expanded {
                                                            "收起思考过程"
                                                        } else {
                                                            "展开思考过程"
                                                        },
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let e = &mut this.pages[i].state.entries[n];
                                                        e.expanded = !e.expanded;
                                                        cx.notify();
                                                    })),
                                                )
                                                .when(entry.expanded, |d| {
                                                    d.child(
                                                        TextView::new(&row.reason)
                                                            .selectable(true)
                                                            .text_size(px(14.))
                                                            .text_color(rgb(MUTED)),
                                                    )
                                                }),
                                        )
                                    })
                                    .child(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .when(user, |d| d.p_3().rounded_lg().bg(rgb(CANVAS)))
                                            .text_size(px(17.))
                                            .line_height(px(27.))
                                            .when(user, |d| {
                                                d.child(gpui_kit::base::SelectableText::new(
                                                    ("user-text", n),
                                                    entry.content.clone(),
                                                ))
                                            })
                                            .when(!user, |d| {
                                                d.child(
                                                    TextView::new(&row.body)
                                                        .selectable(true)
                                                        .w_full(),
                                                )
                                            }),
                                    )
                                    .when(
                                        !entry.content.is_empty(),
                                        |d| {
                                            d.child(
                                                div()
                                                    .flex()
                                                    .gap_1()
                                                    .child(
                                                        button(("copy-message", n), "复制")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.copy(
                                                                        this.pages[i].state.entries
                                                                            [n]
                                                                            .content
                                                                            .clone(),
                                                                        cx,
                                                                    )
                                                                },
                                                            )),
                                                    )
                                                    .when(user, |d| {
                                                        d.child(
                                                            button(("edit-message", n), "编辑")
                                                                .disabled(loading)
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.edit_message(
                                                                            n, window, cx,
                                                                        )
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                    .when(!user, |d| {
                                                        d.child(
                                                            button(
                                                                ("regenerate-message", n),
                                                                "重新生成",
                                                            )
                                                            .disabled(loading)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(u) = this.pages[i]
                                                                        .state
                                                                        .entries[..n]
                                                                        .iter()
                                                                        .rposition(|e| {
                                                                            e.role == "user"
                                                                        })
                                                                    {
                                                                        this.pages[i].cancel();
                                                                        if let Some((
                                                                            history,
                                                                            input,
                                                                        )) = this.pages[i]
                                                                            .state
                                                                            .replay_from(u, None)
                                                                        {
                                                                            this.pages[i]
                                                                                .rows
                                                                                .truncate(u + 1);
                                                                            let mut r = this
                                                                                .request(TABS[i]);
                                                                            r.history = history;
                                                                            r.input = input;
                                                                            this.start_request(
                                                                                r, cx,
                                                                            );
                                                                        }
                                                                    } else if i == 3 {
                                                                        this.analyze_vision(cx);
                                                                    }
                                                                },
                                                            )),
                                                        )
                                                    }),
                                            )
                                        },
                                    )
                                })
                        },
                    ))
                    .when(loading, |d| {
                        d.child(div().text_sm().text_color(rgb(ACCENT)).child("正在生成…"))
                    })
                    .when_some(p.state.error.clone(), |d, e| {
                        d.child(
                            div()
                                .p_3()
                                .bg(rgb(0xfcf0f3))
                                .text_color(rgb(0xb4425a))
                                .rounded_md()
                                .child(e),
                        )
                    }),
            )
    }
    fn model_and_thinking(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let i = index(self.tab);
        div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .child(div().text_xs().text_color(rgb(MUTED)).child("模型"))
            .child(
                div()
                    .w(px(180.))
                    .min_w(px(100.))
                    .child(Input::new(&self.model_input).small()),
            )
            .child(button("model-preset", "切换").on_click(cx.listener(
                move |this, _, window, cx| {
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
                },
            )))
            .when(i != 3, |d| {
                d.child(
                    button(
                        "thinking",
                        if self.thinking {
                            "思考：开"
                        } else {
                            "思考：关"
                        },
                    )
                    .selected(self.thinking)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_thinking(cx))),
                )
            })
    }
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let i = index(self.tab);
        let loading = self.pages[i].state.loading;
        div()
            .id("footer")
            .test_support()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .flex_shrink_0()
            .border_t_1()
            .border_color(rgb(LINE))
            .bg(rgb(0xfbf9fd))
            .when(i >= 2, |d| d.child(Textarea::new(&self.composer)))
            .child(self.model_and_thinking(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_wrap()
                    .when(i == 1 || i == 3, |d| {
                        let detailed = if i == 3 {
                            self.vision_detailed
                        } else {
                            self.detailed
                        };
                        d.child(
                            button("mode-short", if i == 3 { "智能分析" } else { "简短" })
                                .selected(!detailed)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if i == 3 {
                                        this.vision_detailed = false;
                                    } else {
                                        this.detailed = false;
                                    }
                                    this.commit_model(window, cx);
                                    if i == 3 {
                                        this.analyze_vision(cx);
                                    } else {
                                        this.start_current(true, cx);
                                    }
                                })),
                        )
                        .child(
                            button("mode-detailed", if i == 3 { "详细描述" } else { "详细" })
                                .selected(detailed)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if i == 3 {
                                        this.vision_detailed = true;
                                    } else {
                                        this.detailed = true;
                                    }
                                    this.commit_model(window, cx);
                                    if i == 3 {
                                        this.analyze_vision(cx);
                                    } else {
                                        this.start_current(true, cx);
                                    }
                                })),
                        )
                    })
                    .when(i >= 2, |d| {
                        d.child(
                            button(
                                "context",
                                if self.pages[i].state.include_context {
                                    "上下文：开"
                                } else {
                                    "上下文：关"
                                },
                            )
                            .selected(self.pages[i].state.include_context)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.pages[i].state.include_context =
                                        !this.pages[i].state.include_context;
                                    this.touch();
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button("clear-chat", "清空内容")
                                .on_click(cx.listener(|this, _, _, cx| this.clear_context(cx))),
                        )
                    })
                    .child(div().flex_1().min_w(px(12.)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(self.pages[i].state.speed_label()),
                    )
                    .when(loading, |d| {
                        d.child(
                            Button::new("stop")
                                .label("停止")
                                .danger()
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                        )
                    })
                    .when(!loading, |d| {
                        d.child(
                            Button::new("primary-action")
                                .label(if i >= 2 { "发送" } else { "重新生成" })
                                .primary()
                                .small()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if i >= 2 {
                                        this.send(window, cx);
                                    } else {
                                        this.commit_model(window, cx);
                                        this.start_current(true, cx);
                                    }
                                })),
                        )
                    }),
            )
    }
    fn settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w_full()
                    .child(
                        div()
                            .text_size(px(23.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("连接你的 AI 模型"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(MUTED))
                            .child("支持 OpenAI 兼容接口。配置保存在本机，环境变量优先。"),
                    )
                    .child(div().text_sm().child("API Key"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(Input::new(&self.key_input)))
                            .child(
                                button("reveal-key", if self.show_key { "隐藏" } else { "显示" })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.show_key = !this.show_key;
                                        this.key_input.update(cx, |s, cx| {
                                            s.set_masked(!this.show_key, window, cx)
                                        });
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .child("API 地址（完整 chat/completions 地址）"),
                    )
                    .child(Input::new(&self.url_input))
                    .child(div().text_sm().child("文本模型"))
                    .child(Input::new(&self.text_model_input))
                    .child(div().text_sm().child("视觉模型"))
                    .child(Input::new(&self.vision_model_input))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .mt_3()
                            .when(self.config.has_api_key(), |d| {
                                d.child(button("settings-cancel", "取消").on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.show_settings = false;
                                        this.focus_page(window, cx);
                                        cx.notify();
                                    },
                                )))
                            })
                            .child(
                                Button::new("settings-save")
                                    .label("保存并继续")
                                    .primary()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_settings(window, cx)
                                    })),
                            ),
                    ),
            )
    }
}
impl Render for PopTranslate {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("pop-translate")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(SURFACE))
            .text_color(rgb(INK))
            .text_size(px(15.))
            .capture_key_down(cx.listener(|this, event, window, cx| this.key(event, window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, _| this.touch()))
            .on_mouse_move(cx.listener(|this, _, _, _| this.touch()))
            .child(self.header(cx))
            .when(self.show_help, |d| d.child(self.help()))
            .when_some(self.notice.clone(), |d, s| {
                d.child(
                    div()
                        .px_4()
                        .py_2()
                        .text_sm()
                        .text_color(rgb(ACCENT))
                        .bg(rgb(0xf2ebfa))
                        .flex_shrink_0()
                        .child(s),
                )
            })
            .when(self.show_settings, |d| d.child(self.settings_view(cx)))
            .when(!self.show_settings && self.editing_source, |d| {
                d.child(self.source_edit_view(cx))
            })
            .when(!self.show_settings && !self.editing_source, |d| {
                d.when(matches!(self.tab, Tab::Translate | Tab::Explain), |d| {
                    d.child(self.source_block(_window, cx))
                        .child(self.result_view(cx))
                })
                .when(self.tab == Tab::Vision, |d| d.child(self.attachment(cx)))
                .when(matches!(self.tab, Tab::Chat | Tab::Vision), |d| {
                    d.child(self.conversation(cx))
                })
                .child(self.footer(cx))
            })
    }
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
    // Translation and explanation already have all their inputs. Start them
    // before font discovery and GPU/window initialization, retaining early
    // events for the page instead of sending a duplicate request after mounting.
    let initial_request = if config.has_api_key()
        && !source.trim().is_empty()
        && matches!(tab, Tab::Translate | Tab::Explain)
    {
        let request = Request {
            tab,
            source: source.clone(),
            model: config.model.clone(),
            ..Request::default()
        };
        let task = service.start(config.clone(), request.clone(), &runtime);
        Some((request, task))
    } else {
        None
    };
    tracing::debug!(
        elapsed_ms = startup.elapsed().as_millis(),
        "startup: backend ready"
    );
    let system_font = runtime
        .block_on(desktop::run(
            "fc-match",
            &["--format", "%{family}", "sans-serif"],
            None,
            2,
        ))
        .ok()
        .filter(|out| out.status.success())
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .split(',')
                .next()
                .unwrap_or("")
                .trim()
                .to_owned()
        })
        .filter(|font| !font.is_empty());
    tracing::debug!(
        elapsed_ms = startup.elapsed().as_millis(),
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
        Theme::change(ThemeMode::Light, None, cx);
        Theme::update(cx, |theme| {
            theme.font_size = px(15.);
            if let Some(font) = &system_font {
                theme.font_family = font.clone().into();
            }
            theme.radius = px(8.);
            theme.colors.primary = rgb(ACCENT).into();
            theme.colors.primary_foreground = rgb(0xffffff).into();
            theme.colors.button_primary = rgb(ACCENT).into();
            theme.colors.button_primary_foreground = rgb(0xffffff).into();
            theme.colors.button_primary_hover = rgb(0x5c3e80).into();
            theme.colors.button_primary_active = rgb(0x4e346d).into();
            theme.colors.accent = rgb(0xeee7f5).into();
            theme.colors.accent_foreground = rgb(ACCENT).into();
            theme.colors.ring = rgb(0xc1b6ce).into();
        });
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
            Theme::change(ThemeMode::Light, None, cx);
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
        let text="# 标题\n\n正文 **加粗** 与中文换行。\n\n```rust\nfn example() { println!(\"long code line\"); }\n```\n\n".repeat(35);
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
            IconName::Pin,
            IconName::Settings,
            IconName::Keyboard,
            IconName::X,
        ] {
            assert!(
                gpui_kit::assets::AllAssets
                    .load(&icon.path())
                    .unwrap()
                    .is_some()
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
}
