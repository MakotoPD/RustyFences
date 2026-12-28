use super::{super::system::Look, surface};
use gpui::*;
use rf_ui::{
    Icon, IconName as I, h_flex,
    input::{Input, InputEvent, InputState, Textarea},
    tokens::{icon, radius, typography},
    v_flex,
};
use rustyfences::organize::name_matches;
use std::{path::PathBuf, sync::mpsc::Sender};

pub enum Mode {
    Text {
        title: &'static str,
        initial: String,
        hint: &'static str,
        multiline: bool,
    },
    Search(Vec<PathBuf>),
}

pub enum Choice {
    Text(String),
    Path(PathBuf),
}

pub fn show(app: &mut App, look: Look, mode: Mode, reply: Sender<Choice>) {
    let p = surface::Palette::from(&look);
    app.set_global(rf_ui::Theme {
        dark: look.dark(),
        material: rf_ui::look::Material::Automatic,
        card: p.card,
        text: p.text,
        text_secondary: p.muted,
        border: p.border,
        accent: p.accent,
        font_family: look.font.clone().into(),
        animations: || true,
    });
    let (title, initial, hint, height, multiline) = match &mode {
        Mode::Text {
            title,
            initial,
            hint,
            multiline,
        } => (
            *title,
            initial.clone(),
            *hint,
            if *multiline { 418. } else { 190. },
            *multiline,
        ),
        Mode::Search(_) => (
            "Search fences",
            String::new(),
            "Find a file or folder",
            430.,
            false,
        ),
    };
    let bounds = Bounds::centered(None, size(px(590.), px(height)), app);
    let _ = app.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::Floating,
            is_resizable: false,
            window_background: WindowBackgroundAppearance::Blurred,
            ..rf_ui::title_bar::window_options()
        },
        move |window, cx| {
            window.set_window_title(title);
            window.set_rem_size(px(16. * f32::from(look.text_percent) / 100.));
            surface::style(surface::hwnd(window), look.dark(), false);
            cx.new(|cx| {
                let input = cx.new(|cx| {
                    let mut field = InputState::new(window, cx)
                        .placeholder(hint)
                        .default_value(initial.to_owned());
                    if multiline {
                        field = field.rows(10);
                    }
                    field.set_context_menu_enabled(false);
                    field
                });
                input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
                let sub =
                    cx.subscribe_in(
                        &input,
                        window,
                        |view: &mut Finder, _, event, w, cx| match event {
                            InputEvent::Change => {
                                view.selected = 0;
                                cx.notify();
                            }
                            InputEvent::PressEnter { .. } if !view.multiline => view.submit(w, cx),
                            _ => {}
                        },
                    );
                Finder {
                    input,
                    title,
                    mode,
                    multiline,
                    selected: 0,
                    reply,
                    palette: p,
                    _input: sub,
                }
            })
        },
    );
}

struct Finder {
    input: Entity<InputState>,
    title: &'static str,
    mode: Mode,
    multiline: bool,
    selected: usize,
    reply: Sender<Choice>,
    palette: surface::Palette,
    _input: Subscription,
}

impl Finder {
    fn results<'a>(&'a self, cx: &App) -> impl Iterator<Item = &'a PathBuf> {
        let query = self.input.read(cx).value();
        let paths = match &self.mode {
            Mode::Search(paths) => paths.as_slice(),
            _ => &[],
        };
        paths
            .iter()
            .filter(move |path| {
                name_matches(
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    &query,
                )
            })
            .take(80)
    }

    fn submit(&self, window: &mut Window, cx: &App) {
        match self.mode {
            Mode::Text { .. } => {
                let _ = self
                    .reply
                    .send(Choice::Text(self.input.read(cx).value().to_string()));
            }
            Mode::Search(_) => {
                if let Some(path) = self.results(cx).nth(self.selected) {
                    let _ = self.reply.send(Choice::Path(path.clone()));
                } else {
                    return;
                }
            }
        }
        window.remove_window();
    }
}

impl Render for Finder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let field = if self.multiline {
            Textarea::dialog(&self.input, |_, _, _, _| {}, p.card, Some(p.border))
                .into_any_element()
        } else {
            Input::new(&self.input, |_, _, _, _| {})
                .clear_button("Clear")
                .into_any_element()
        };
        let content = match &self.mode {
            Mode::Text { .. } => div()
                .flex()
                .justify_end()
                .child(
                    div()
                        .id("save")
                        .role(Role::Button)
                        .aria_label("Apply")
                        .px_4()
                        .py_2()
                        .rounded(radius::SMALL)
                        .bg(p.accent)
                        .text_color(p.accent_text)
                        .cursor_pointer()
                        .child("Apply")
                        .on_click(cx.listener(|view, _, window, cx| view.submit(window, cx))),
                )
                .into_any_element(),
            Mode::Search(_) => {
                let results = self.results(cx).cloned().collect::<Vec<_>>();
                v_flex()
                    .id("results")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(
                        results
                            .is_empty()
                            .then(|| div().p_3().text_color(p.muted).child("No matching files")),
                    )
                    .children(results.into_iter().enumerate().map(|(index, path)| {
                        let label = path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let location = path
                            .parent()
                            .map_or_else(String::new, |parent| parent.display().to_string());
                        h_flex()
                            .id(("result", index))
                            .role(Role::Button)
                            .aria_label(label.clone())
                            .gap_3()
                            .rounded(radius::SMALL)
                            .px_3()
                            .py_2()
                            .cursor_pointer()
                            .bg(if index == self.selected {
                                p.pressed
                            } else {
                                transparent_black()
                            })
                            .hover(|style| style.bg(p.hover))
                            .child(Icon::new(I::File).size(icon::MD))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().truncate().child(label))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_xs()
                                            .text_color(p.muted)
                                            .child(location),
                                    ),
                            )
                            .on_click(cx.listener(move |view, _, window, _| {
                                let _ = view.reply.send(Choice::Path(path.clone()));
                                window.remove_window();
                            }))
                    }))
                    .into_any_element()
            }
        };
        let bar = rf_ui::title_bar::TitleBar {
            surface: rf_ui::title_bar::Surface::Window {
                background: transparent_black(),
                text: p.text,
                hover: p.hover,
                pressed: p.pressed,
            },
            labels: rf_ui::title_bar::Labels {
                close: "Close",
                minimize: "Minimize",
                maximize: "Maximize",
                restore: "Restore",
            },
            height: rf_ui::tokens::caption::HEIGHT,
            content: typography::BODY
                .apply(div())
                .child(self.title)
                .into_any_element(),
        };
        v_flex()
            .id("find")
            .size_full()
            .overflow_hidden()
            .bg(p.window)
            .text_color(p.text)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, w, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => w.remove_window(),
                    "down" if matches!(view.mode, Mode::Search(_)) => {
                        view.selected =
                            (view.selected + 1).min(view.results(cx).count().saturating_sub(1));
                        cx.notify();
                    }
                    "up" if matches!(view.mode, Mode::Search(_)) => {
                        view.selected = view.selected.saturating_sub(1);
                        cx.notify();
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(bar)
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_3()
                    .child(field)
                    .child(content),
            )
    }
}
