use super::{
    super::{
        locale::Locale,
        menu::{Mark, Row},
        system::{self, Look},
    },
    surface,
};
use gpui::*;
use rf_ui::{
    Icon, IconName, h_flex,
    tokens::{self, icon, radius},
    v_flex,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub enum Entry {
    Action(String, Mark, bool, usize),
    Group(String, Mark, Arc<[Entry]>),
    Separator,
}

impl Entry {
    pub fn collect<T>(
        rows: Vec<Row<T>>,
        actions: &mut Vec<Option<T>>,
        locale: Locale,
    ) -> Vec<Self> {
        rows.into_iter()
            .map(|row| match row {
                Row::Item(label, mark, checked, action) => {
                    let id = actions.len();
                    actions.push(Some(action));
                    Self::Action(label.localize(locale), mark, checked, id)
                }
                Row::Group(label, mark, rows) => Self::Group(
                    label.localize(locale),
                    mark,
                    Self::collect(rows, actions, locale).into(),
                ),
                Row::Separator => Self::Separator,
            })
            .collect()
    }

    fn label(&self) -> &str {
        match self {
            Self::Action(label, ..) | Self::Group(label, ..) => label,
            Self::Separator => "",
        }
    }
}

pub fn show(
    app: &mut App,
    rows: Vec<Entry>,
    look: Look,
    at: POINT,
    liquid: bool,
    mut invocation: Invocation,
    reply: Sender<usize>,
) {
    if invocation.cancel.load(Ordering::Relaxed) {
        return;
    }
    let session = Rc::new(Session {
        popup: surface::popup(&look, liquid),
        look,
        levels: RefCell::new(Vec::new()),
        reply: RefCell::new(Some(reply)),
    });
    open_level(app, session.clone(), rows.into(), at, None);
    if session.levels.borrow().is_empty() {
        return;
    }
    app.spawn(async move |cx| {
        let mut last_buttons = buttons();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(12))
                .await;
            let current = buttons();
            let pressed = current & !last_buttons != 0;
            last_buttons = current;
            if !cx.update(|app| {
                if session.reply.borrow().is_none() {
                    return false;
                }
                let point = system::cursor();
                // SAFETY: This only reads the foreground window handle.
                let foreground = unsafe { GetForegroundWindow() };
                let levels = session.levels.borrow();
                let active = levels.iter().any(|level| level.hwnd == foreground);
                let outside = pressed
                    && !levels.iter().any(|level| {
                        screen_rect(level.hwnd).is_some_and(|rect| {
                            rect.left <= point.x
                                && point.x < rect.right
                                && rect.top <= point.y
                                && point.y < rect.bottom
                        })
                    });
                let lost = levels
                    .first()
                    .is_none_or(|root| screen_rect(root.hwnd).is_none());
                drop(levels);
                if lost
                    || outside
                    || invocation.cancel.load(Ordering::Relaxed)
                    || invocation.focus_left(foreground, active)
                {
                    session.finish(None, app);
                    return false;
                }
                true
            }) {
                break;
            }
        }
    })
    .detach();
}

pub struct Invocation {
    owner: isize,
    initial_foreground: isize,
    activated: bool,
    cancel: Arc<AtomicBool>,
}

impl Invocation {
    pub fn new(owner: HWND, foreground: HWND, cancel: Arc<AtomicBool>) -> Self {
        Self {
            owner: owner.0 as isize,
            initial_foreground: foreground.0 as isize,
            activated: false,
            cancel,
        }
    }

    fn focus_left(&mut self, foreground: HWND, in_menu: bool) -> bool {
        self.activated |= in_menu;
        let foreground = foreground.0 as isize;
        // Windows can keep focus on the invoker or briefly report no foreground at all.
        // A genuine transition to another window still dismisses the cascade.
        !in_menu
            && foreground != 0
            && foreground != self.owner
            && (self.activated || foreground != self.initial_foreground)
    }
}

#[derive(Clone, Copy)]
struct Level {
    handle: WindowHandle<MenuView>,
    hwnd: HWND,
    parent_row: Option<usize>,
}

struct Session {
    look: Look,
    popup: rf_ui::look::Popup,
    levels: RefCell<Vec<Level>>,
    reply: RefCell<Option<Sender<usize>>>,
}

impl Session {
    fn trim(&self, count: usize, app: &mut App) {
        let closed = {
            let mut levels = self.levels.borrow_mut();
            let count = count.min(levels.len());
            levels.split_off(count)
        };
        for level in closed.into_iter().rev() {
            let _ = level
                .handle
                .update(app, |_, window, _| window.remove_window());
        }
    }

    fn finish(self: &Rc<Self>, choice: Option<usize>, app: &mut App) {
        let reply = self.reply.borrow_mut().take();
        let session = self.clone();
        app.defer(move |app| {
            session.trim(0, app);
            if let (Some(reply), Some(choice)) = (reply, choice) {
                let _ = reply.send(choice);
            }
        });
    }
}

fn buttons() -> u8 {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .into_iter()
        .enumerate()
        .fold(0, |mask, (i, button)| {
            // SAFETY: Read the current state of only the three pointer buttons.
            mask | (u8::from(unsafe { GetAsyncKeyState(i32::from(button.0)) } < 0) << i)
        })
}

fn screen_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: The output lives through the call. A closed window returns an error.
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    Some(rect)
}

fn open_level(
    app: &mut App,
    session: Rc<Session>,
    rows: Arc<[Entry]>,
    at: POINT,
    parent: Option<(RECT, usize)>,
) {
    let look = &session.look;
    let popup = session.popup;
    let depth = session.levels.borrow().len();
    let width = rows
        .iter()
        .map(|row| row.label().chars().count())
        .max()
        .unwrap_or(0) as f32;
    let width = (width * 7. * f32::from(look.text_percent) / 100. + 68.).clamp(222., 420.);
    let area = system::work_at(at);
    let scale = system::dpi_at(at) as f32 / 96.;
    let max_height = (area.height as f32 / scale - 12.).max(40.);
    let height = height(&rows, look, popup.glass()).min(max_height);
    let width_px = width * scale;
    let height_px = height * scale;
    let x = if let Some((parent, _)) = parent {
        // Adjacent to the parent with a small overlap so the pointer can cross the seam.
        let right = parent.right as f32 - 2. * scale;
        if right + width_px <= area.right() as f32 {
            right
        } else {
            parent.left as f32 - width_px + 2. * scale
        }
    } else if at.x as f32 + width_px > area.right() as f32 {
        at.x as f32 - width_px
    } else {
        at.x as f32
    };
    let y = if parent.is_some() {
        (at.y as f32 - 6. * scale).min(area.bottom() as f32 - height_px)
    } else if at.y as f32 + height_px > area.bottom() as f32 {
        at.y as f32 - height_px
    } else {
        at.y as f32
    };
    let bounds = Bounds::new(
        point(
            px(x.max(area.x as f32) / scale),
            px(y.max(area.y as f32) / scale),
        ),
        size(px(width), px(height)),
    );
    let state = session.clone();
    let opened = app.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: parent.is_none(),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: popup.background(true),
            inactive_frame_interval: None,
            ..Default::default()
        },
        move |window, cx| {
            let hwnd = surface::hwnd(window);
            let native = HWND(hwnd as *mut _);
            let look = &state.look;
            surface::style(hwnd, look.dark(), true);
            if depth > 0 {
                // SAFETY: GPUI created this popup on this thread. Keep parent keyboard focus
                // while the secondary window still receives mouse events.
                unsafe {
                    let style = GetWindowLongPtrW(native, GWL_EXSTYLE);
                    SetWindowLongPtrW(native, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
                }
            }
            window.set_rem_size(px(16. * f32::from(look.text_percent) / 100.));
            let glass = popup
                .glass()
                .then(|| surface::Glass::start(hwnd, look.dark()))
                .flatten();
            cx.new(|cx: &mut Context<MenuView>| {
                let focus = cx.focus_handle();
                if depth == 0 {
                    focus.focus(window, cx);
                }
                let watch = glass.is_some().then(|| {
                    cx.spawn_in(window, async |view, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(50))
                                .await;
                            if !view
                                .update_in(cx, |this, window, cx| {
                                    let Some(glass) = this.glass.as_mut() else {
                                        return false;
                                    };
                                    let before = glass.ready();
                                    let next =
                                        glass.poll(window, WindowBackgroundAppearance::Transparent);
                                    if before != glass.ready() {
                                        cx.notify();
                                    }
                                    next && !glass.ready()
                                })
                                .unwrap_or(false)
                            {
                                break;
                            }
                        }
                    })
                });
                MenuView {
                    rows,
                    session: state.clone(),
                    depth,
                    glass,
                    selected: None,
                    hover: None,
                    hovered: None,
                    scroll: ScrollHandle::new(),
                    focus,
                    _watch: watch,
                }
            })
        },
    );
    if let Ok(handle) = opened
        && let Ok(hwnd) = handle.update(app, |_, window, _| HWND(surface::hwnd(window) as *mut _))
    {
        session.levels.borrow_mut().push(Level {
            handle,
            hwnd,
            parent_row: parent.map(|(_, row)| row),
        });
    }
}

fn row_height(look: &Look, liquid: bool) -> f32 {
    let base = match (look.compact_menus, liquid) {
        (true, false) => 24.,
        (true, true) => 26.,
        (false, false) => 32.,
        (false, true) => 34.,
    };
    (14. * f32::from(look.text_percent) / 100. + 12.).max(base)
}

fn height(rows: &[Entry], look: &Look, liquid: bool) -> f32 {
    let row = row_height(look, liquid);
    12. + rows
        .iter()
        .map(|r| {
            if matches!(r, Entry::Separator) {
                9.
            } else {
                row
            }
        })
        .sum::<f32>()
}

struct MenuView {
    rows: Arc<[Entry]>,
    session: Rc<Session>,
    depth: usize,
    glass: Option<surface::Glass>,
    selected: Option<usize>,
    hover: Option<Task<()>>,
    hovered: Option<usize>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    _watch: Option<Task<()>>,
}

impl MenuView {
    fn open_child(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .session
            .levels
            .borrow()
            .get(self.depth + 1)
            .is_some_and(|level| level.parent_row == Some(index))
        {
            return;
        }
        self.session.trim(self.depth + 1, cx);
        if let Some(Entry::Group(_, _, rows)) = self.rows.get(index)
            && let Some(parent) = screen_rect(HWND(surface::hwnd(window) as *mut _))
        {
            let rh = row_height(&self.session.look, self.session.popup.glass());
            let offset = self.rows[..index]
                .iter()
                .map(|row| {
                    if matches!(row, Entry::Separator) {
                        9.
                    } else {
                        rh
                    }
                })
                .sum::<f32>();
            let scale = system::dpi_at(POINT {
                x: parent.left + 5,
                y: parent.top + 5,
            }) as f32
                / 96.;
            let y = parent.top
                + ((6. + offset + f32::from(self.scroll.offset().y)) * scale).round() as i32;
            let point = POINT {
                x: parent.left + 5,
                y: y.clamp(parent.top, parent.bottom - 1),
            };
            open_level(
                cx,
                self.session.clone(),
                rows.clone(),
                point,
                Some((parent, index)),
            );
        }
        cx.notify();
    }

    fn choice(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.rows.get(index) {
            Some(Entry::Action(_, _, _, id)) => self.session.finish(Some(*id), cx),
            Some(Entry::Group(..)) => self.open_child(index, window, cx),
            _ => {}
        }
    }

    fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            key @ ("right" | "enter") => {
                if let Some(i) = self.selected
                    && (key == "enter" || matches!(self.rows.get(i), Some(Entry::Group(..))))
                {
                    self.choice(i, window, cx);
                }
            }
            key @ ("up" | "down") if !self.rows.is_empty() => {
                let len = self.rows.len();
                let start = self
                    .selected
                    .unwrap_or(if key == "up" { 0 } else { len - 1 });
                self.selected = (1..=len)
                    .map(|step| (start + if key == "up" { len - step } else { step }) % len)
                    .find(|i| !matches!(self.rows[*i], Entry::Separator));
                cx.notify();
            }
            _ => (),
        }
    }

    fn route_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let (count, last) = {
            let levels = self.session.levels.borrow();
            (levels.len(), levels.last().copied())
        };
        match key {
            "escape" => self.session.finish(None, cx),
            "left" if count > 1 => {
                let session = self.session.clone();
                cx.defer(move |cx| session.trim(count - 1, cx));
            }
            "up" | "down" | "right" | "enter" => {
                if count > 1
                    && self.depth == 0
                    && let Some(last) = last
                {
                    let _ = last
                        .handle
                        .update(cx, |view, window, cx| view.key(key, window, cx));
                } else {
                    self.key(key, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for MenuView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = &self.session.look;
        let p = surface::Palette::from(look);
        let popup = self.session.popup;
        let liquid = popup.glass();
        let font = font(look.font.clone());
        let open = self
            .session
            .levels
            .borrow()
            .get(self.depth + 1)
            .and_then(|next| next.parent_row);
        let items = v_flex()
            .p(px(6.))
            .size_full()
            .rounded(if liquid {
                radius::LARGE
            } else {
                radius::MEDIUM
            })
            .bg(surface::popup_fill(
                look,
                popup,
                self.glass.as_ref().is_some_and(surface::Glass::ready),
            ))
            .font(font)
            .text_color(p.text)
            .id("fence-menu")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .role(Role::Menu)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::route_key));
        let make_row = |index: usize, label: &str, mark: Mark, checked: bool, submenu: bool| {
            let glyph = if checked {
                IconName::Check
            } else {
                mark.glyph()
            };
            tokens::typography::BODY
                .apply(h_flex())
                .id(("item", index))
                .role(Role::MenuItem)
                .w_full()
                .h(px(row_height(look, liquid)))
                .min_w_0()
                .flex_shrink_0()
                .px_2()
                .gap_2()
                .rounded(if liquid { radius::PILL } else { radius::SMALL })
                .bg(if self.selected == Some(index) || open == Some(index) {
                    p.hover
                } else {
                    transparent_black()
                })
                .hover(|style| style.bg(p.hover))
                .active(|style| style.bg(p.pressed))
                .cursor_pointer()
                .text_color(if matches!(mark, Mark::Remove) {
                    p.danger
                } else {
                    p.text
                })
                .child(Icon::new(glyph).size(icon::MD).text_color(if checked {
                    p.accent
                } else {
                    p.muted
                }))
                .child(div().min_w_0().flex_1().truncate().child(label.to_owned()))
                .children(submenu.then(|| {
                    Icon::new(IconName::ChevronRight)
                        .size(icon::SM)
                        .text_color(p.muted)
                }))
                .on_click(cx.listener(move |view, _, window, cx| view.choice(index, window, cx)))
                .on_hover(cx.listener(move |view, on: &bool, window, cx| {
                    if *on {
                        view.hovered = Some(index);
                        view.hover = Some(cx.spawn_in(window, async move |view, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(145))
                                .await;
                            let _ = view.update_in(cx, |view, window, cx| {
                                if view.hovered == Some(index) {
                                    view.selected = Some(index);
                                    view.open_child(index, window, cx);
                                }
                            });
                        }));
                    } else if view.hovered == Some(index) {
                        view.hovered = None;
                        view.hover = None;
                    }
                }))
        };
        items.children(self.rows.iter().enumerate().map(|(i, entry)| {
            match entry {
                Entry::Action(label, mark, checked, _) => {
                    make_row(i, label, *mark, *checked, false).into_any_element()
                }
                Entry::Group(label, mark, _) => {
                    make_row(i, label, *mark, false, true).into_any_element()
                }
                Entry::Separator => div()
                    .h(px(9.))
                    .flex_shrink_0()
                    .px_2()
                    .flex()
                    .items_center()
                    .child(div().w_full().h(px(1.)).bg(p.divider))
                    .into_any_element(),
            }
        }))
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn menu_survives_focus_staying_with_the_fence_after_a_tab_switch() {
    let owner = HWND(std::ptr::without_provenance_mut(1));
    let initial_foreground = HWND(std::ptr::without_provenance_mut(2));
    let popup = HWND(std::ptr::without_provenance_mut(3));
    let other = HWND(std::ptr::without_provenance_mut(4));
    let mut invocation = Invocation::new(owner, initial_foreground, Arc::default());
    // Test only compares the handles. It does not pass them to Win32.
    assert!(!invocation.focus_left(initial_foreground, false));
    assert!(!invocation.focus_left(owner, false));
    assert!(!invocation.focus_left(HWND::default(), false));
    assert!(!invocation.focus_left(popup, true));
    assert!(!invocation.focus_left(HWND::default(), false));
    assert!(!invocation.focus_left(owner, false));
    assert!(invocation.focus_left(other, false));
}

#[cfg(test)]
pub(crate) fn test_cascade() {
    let (result, observed) = std::sync::mpsc::channel();
    gpui_platform::application()
        .with_assets(rf_ui::IconAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |app| {
            let look = Look::default();
            let (reply, cancelled) = std::sync::mpsc::channel();
            let session = Rc::new(Session {
                popup: surface::popup(&look, false),
                look,
                levels: RefCell::new(Vec::new()),
                reply: RefCell::new(Some(reply)),
            });
            let at = POINT { x: 120, y: 120 };
            open_level(
                app,
                session.clone(),
                vec![Entry::Group(
                    "View".into(),
                    Mark::Sort,
                    vec![Entry::Action("Icons".into(), Mark::Sort, false, 1)].into(),
                )]
                .into(),
                at,
                None,
            );
            let root = session.levels.borrow()[0];
            root.handle
                .update(app, |view, window, cx| view.open_child(0, window, cx))
                .unwrap();
            let child = session.levels.borrow()[1];
            let (parent, next) = (
                screen_rect(root.hwnd).unwrap(),
                screen_rect(child.hwnd).unwrap(),
            );
            assert_ne!(root.hwnd, child.hwnd);
            let overlap = next.right.min(parent.right) - next.left.max(parent.left);
            assert!(overlap < 25);
            session.finish(None, app);
            app.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                cx.update(|app| {
                    let _ = result.send(
                        session.levels.borrow().is_empty()
                            && cancelled.try_recv()
                                == Err(std::sync::mpsc::TryRecvError::Disconnected),
                    );
                    app.quit();
                });
            })
            .detach();
        });
    assert_eq!(observed.try_recv(), Ok(true));
}
