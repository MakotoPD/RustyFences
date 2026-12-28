use super::{
    super::{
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
use std::{sync::mpsc::Sender, time::Duration};
use windows::Win32::Foundation::POINT;

pub enum Entry {
    Action(String, Mark, bool, usize),
    Group(String, Mark, Vec<Entry>),
    Separator,
}

impl Entry {
    pub fn collect<T>(rows: Vec<Row<T>>, actions: &mut Vec<Option<T>>) -> Vec<Self> {
        rows.into_iter()
            .map(|row| match row {
                Row::Item(label, mark, checked, action) => {
                    let id = actions.len();
                    actions.push(Some(action));
                    Self::Action(label, mark, checked, id)
                }
                Row::Group(label, mark, rows) => {
                    Self::Group(label, mark, Self::collect(rows, actions))
                }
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
    reply: Sender<usize>,
) {
    let popup = surface::popup(&look, liquid);
    let width = rows
        .iter()
        .map(|row| row.label().chars().count())
        .max()
        .unwrap_or(0) as f32;
    let width = (width * 7. * f32::from(look.text_percent) / 100. + 68.).clamp(222., 420.);
    let area = system::work_at(at);
    let scale = system::dpi_at(at) as f32 / 96.;
    let max_height = (area.height as f32 / scale - 12.).max(40.);
    let height = height(&rows, &look, popup.glass()).min(max_height);
    let x = if at.x as f32 + width * scale > area.right() as f32 {
        at.x as f32 - width * scale
    } else {
        at.x as f32
    };
    let y = if at.y as f32 + height * scale > area.bottom() as f32 {
        at.y as f32 - height * scale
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
    let _ = app.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: popup.background(true),
            inactive_frame_interval: None,
            ..Default::default()
        },
        move |window, cx| {
            let hwnd = surface::hwnd(window);
            surface::style(hwnd, look.dark(), true);
            window.set_rem_size(px(16. * f32::from(look.text_percent) / 100.));
            let glass = popup
                .glass()
                .then(|| surface::Glass::start(hwnd, look.dark()))
                .flatten();
            cx.new(|cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                let active = cx.observe_window_activation(window, |this: &mut MenuView, w, _| {
                    if w.is_window_active() {
                        this.was_active = true;
                    } else if this.was_active {
                        w.remove_window();
                    }
                });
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
                    path: Vec::new(),
                    look,
                    popup,
                    glass,
                    reply,
                    selected: None,
                    width,
                    max_height,
                    focus,
                    was_active: window.is_window_active(),
                    _active: active,
                    _watch: watch,
                }
            })
        },
    );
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
    rows: Vec<Entry>,
    path: Vec<usize>,
    look: Look,
    popup: rf_ui::look::Popup,
    glass: Option<surface::Glass>,
    reply: Sender<usize>,
    selected: Option<usize>,
    width: f32,
    max_height: f32,
    focus: FocusHandle,
    was_active: bool,
    _active: Subscription,
    _watch: Option<Task<()>>,
}

impl MenuView {
    fn rows(&self) -> &[Entry] {
        let mut rows = self.rows.as_slice();
        for &index in &self.path {
            if let Entry::Group(_, _, sub) = &rows[index] {
                rows = sub;
            }
        }
        rows
    }

    fn choice(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index == usize::MAX {
            self.path.pop();
        } else {
            match self.rows().get(index) {
                Some(Entry::Action(_, _, _, id)) => {
                    let _ = self.reply.send(*id);
                    window.remove_window();
                    return;
                }
                Some(Entry::Group(..)) => self.path.push(index),
                _ => return,
            }
        }
        self.selected = None;
        let mut height = height(self.rows(), &self.look, self.popup.glass());
        if !self.path.is_empty() {
            height += row_height(&self.look, self.popup.glass());
        }
        window.resize(size(px(self.width), px(height.min(self.max_height))));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        match event.keystroke.key.as_str() {
            "escape" => window.remove_window(),
            "left" if !self.path.is_empty() => self.choice(usize::MAX, window, cx),
            key @ ("right" | "enter") => {
                if let Some(i) = self.selected
                    && (key == "enter" || matches!(self.rows().get(i), Some(Entry::Group(..))))
                {
                    self.choice(i, window, cx);
                }
            }
            key @ ("up" | "down") if !rows.is_empty() => {
                let len = rows.len();
                let start = self
                    .selected
                    .unwrap_or(if key == "up" { 0 } else { len - 1 });
                self.selected = (1..=len)
                    .map(|step| (start + if key == "up" { len - step } else { step }) % len)
                    .find(|i| !matches!(rows[*i], Entry::Separator));
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for MenuView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = surface::Palette::from(&self.look);
        let liquid = self.popup.glass();
        let font = font(self.look.font.clone());
        let mut items = v_flex()
            .p(px(6.))
            .size_full()
            .rounded(if liquid {
                radius::LARGE
            } else {
                radius::MEDIUM
            })
            .bg(surface::popup_fill(
                &self.look,
                self.popup,
                self.glass.as_ref().is_some_and(surface::Glass::ready),
            ))
            .font(font)
            .text_color(p.text)
            .id("fence-menu")
            .overflow_y_scroll()
            .role(Role::Menu)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key));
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
                .h(px(row_height(&self.look, liquid)))
                .min_w_0()
                .flex_shrink_0()
                .px_2()
                .gap_2()
                .rounded(if liquid { radius::PILL } else { radius::SMALL })
                .bg(if self.selected == Some(index) {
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
        };
        if !self.path.is_empty() {
            items = items.child(make_row(usize::MAX, "Back", Mark::Back, false, false));
        }
        items.children(self.rows().iter().enumerate().map(|(i, entry)| {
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
