use super::{
    super::system::{self, Look},
    surface,
};
use gpui::*;
use rf_ui::{
    Icon, IconName as I, h_flex, title_bar,
    tokens::{self, BORDER, icon, radius, space, typography},
    v_flex,
};
use rustyfences::layout::{Appearance, Material, Theme};
use std::{sync::mpsc::Sender, time::Duration};
use windows::Win32::Foundation::HWND;

const THEMES: [(Theme, &str); 4] = [
    (Theme::Host, "Follow RustyFiles"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
    (Theme::Black, "Black"),
];
const MATERIALS: [(Material, &str); 6] = [
    (Material::Host, "Follow RustyFiles"),
    (Material::LiquidGlass, "Liquid Glass"),
    (Material::Blur, "Acrylic"),
    (Material::Glass, "Mica"),
    (Material::MicaAlt, "Mica Alt"),
    (Material::Solid, "Solid"),
];
const DENSITY: [(Option<bool>, &str); 3] = [
    (None, "Follow RustyFiles"),
    (Some(false), "Standard"),
    (Some(true), "Compact"),
];
const MOTION: [(Option<bool>, &str); 3] = [
    (None, "Follow RustyFiles"),
    (Some(true), "On"),
    (Some(false), "Off"),
];
const NAMES: [(bool, &str); 2] = [(false, "Show"), (true, "Hide")];
const LABELS: title_bar::Labels = title_bar::Labels {
    close: "Close",
    minimize: "Minimize",
    maximize: "Maximize",
    restore: "Restore",
};

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Theme,
    Material,
    Menus,
    Items,
    Motion,
    Names,
    QuickHide,
    SnapEdges,
    SnapFences,
    SnapCenter,
    SnapCells,
    SnapDistance,
    SnapGap,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Appearance,
    Glass,
    Snapping,
}

const ON_OFF: [(bool, &str); 2] = [(false, "Off"), (true, "On")];
const SNAP_DISTANCES: [(u32, &str); 4] = [(8, "8 px"), (12, "12 px"), (18, "18 px"), (28, "28 px")];
const SNAP_GAPS: [(u32, &str); 4] = [(0, "0 px"), (4, "4 px"), (8, "8 px"), (16, "16 px")];

#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Opacity,
    Text,
    Frost,
    Tint,
    Refraction,
    Saturation,
    Surface,
}

pub fn show(
    app: &mut App,
    draft: Appearance,
    host: Look,
    available: bool,
    reply: Sender<Appearance>,
) {
    let look = host.resolved(&draft);
    let fallback = surface::window_background(&look, draft.material);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(880.), px(690.)),
            app,
        ))),
        is_resizable: true,
        window_min_size: Some(size(px(680.), px(440.))),
        window_background: fallback,
        ..title_bar::window_options()
    };
    let _ = app.open_window_sync(options, move |window, cx| {
        let hwnd = surface::hwnd(window);
        window.set_window_title("RustyFences Settings");
        surface::style(hwnd, look.dark(), false);
        let glass = (look.material(draft.material) == Material::LiquidGlass)
            .then(|| surface::Glass::start(hwnd, look.dark()))
            .flatten();
        cx.new(|cx| {
            let watch = glass.is_some().then(|| {
                cx.spawn_in(window, async move |view, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                        if !view
                            .update_in(cx, |this: &mut SettingsView, window, cx| {
                                let Some(glass) = this.glass.as_mut() else {
                                    return false;
                                };
                                let before = glass.ready();
                                let next = glass.poll(window, fallback);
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
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            SettingsView {
                host,
                draft,
                available,
                reply,
                page: Page::Appearance,
                expanded: None,
                glass,
                fallback,
                focus,
                scroll: ScrollHandle::new(),
                _watch: watch,
            }
        })
    });
}

struct SettingsView {
    host: Look,
    draft: Appearance,
    available: bool,
    reply: Sender<Appearance>,
    page: Page,
    expanded: Option<Choice>,
    glass: Option<surface::Glass>,
    fallback: WindowBackgroundAppearance,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _watch: Option<Task<()>>,
}

impl SettingsView {
    fn update_look(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let look = self.host.resolved(&self.draft);
        surface::style(surface::hwnd(w), look.dark(), false);
        self.fallback = surface::window_background(&look, self.draft.material);
        if self.glass.is_none() {
            w.set_background_appearance(self.fallback);
        }
        cx.notify();
    }

    fn apply(&self, window: &mut Window) {
        let _ = self.reply.send(self.draft.clone());
        window.remove_window();
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = Appearance {
            title_opacity: self.draft.title_opacity,
            hide_file_names: self.draft.hide_file_names,
            desktop_double_click: self.draft.desktop_double_click,
            snapping: self.draft.snapping,
            ..Appearance::default()
        };
        self.expanded = None;
        self.update_look(window, cx);
    }

    fn values(&self, which: Choice) -> Vec<(String, bool)> {
        fn names<T: PartialEq>(choices: &[(T, &str)], current: T) -> Vec<(String, bool)> {
            choices
                .iter()
                .map(|(value, label)| (label.to_string(), *value == current))
                .collect()
        }
        match which {
            Choice::Theme => names(&THEMES, self.draft.theme),
            Choice::Material => names(&MATERIALS, self.draft.material),
            Choice::Menus => names(&DENSITY, self.draft.compact_menus),
            Choice::Items => names(&DENSITY, self.draft.compact_items),
            Choice::Motion => names(&MOTION, self.draft.animations),
            Choice::Names => names(&NAMES, self.draft.hide_file_names),
            Choice::QuickHide => names(&ON_OFF, self.draft.desktop_double_click),
            Choice::SnapEdges => names(&ON_OFF, self.draft.snapping.monitor_edges),
            Choice::SnapFences => names(&ON_OFF, self.draft.snapping.other_fences),
            Choice::SnapCenter => names(&ON_OFF, self.draft.snapping.center_lines),
            Choice::SnapCells => names(&ON_OFF, self.draft.snapping.resize_cells),
            Choice::SnapDistance => names(&SNAP_DISTANCES, self.draft.snapping.distance),
            Choice::SnapGap => names(&SNAP_GAPS, self.draft.snapping.gap),
        }
    }

    fn choose(&mut self, which: Choice, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        match which {
            Choice::Theme => self.draft.theme = THEMES[index].0,
            Choice::Material => self.draft.material = MATERIALS[index].0,
            Choice::Menus => self.draft.compact_menus = DENSITY[index].0,
            Choice::Items => self.draft.compact_items = DENSITY[index].0,
            Choice::Motion => self.draft.animations = MOTION[index].0,
            Choice::Names => self.draft.hide_file_names = NAMES[index].0,
            Choice::QuickHide => self.draft.desktop_double_click = index == 1,
            Choice::SnapEdges => self.draft.snapping.monitor_edges = index == 1,
            Choice::SnapFences => self.draft.snapping.other_fences = index == 1,
            Choice::SnapCenter => self.draft.snapping.center_lines = index == 1,
            Choice::SnapCells => self.draft.snapping.resize_cells = index == 1,
            Choice::SnapDistance => self.draft.snapping.distance = SNAP_DISTANCES[index].0,
            Choice::SnapGap => self.draft.snapping.gap = SNAP_GAPS[index].0,
        }
        self.expanded = None;
        self.update_look(window, cx);
    }

    fn setting_choice(
        &self,
        which: Choice,
        glyph: I,
        title: &'static str,
        p: surface::Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let values = self.values(which);
        let selected = values
            .iter()
            .find(|(_, selected)| *selected)
            .map(|(label, _)| label.clone())
            .unwrap_or_default();
        let trigger = button(("choice", which as usize), selected, p, false)
            .justify_between()
            .min_w(px(174.))
            .child(Icon::new(I::ChevronDown).size(icon::SM).text_color(p.muted))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.expanded = if view.expanded == Some(which) {
                    None
                } else {
                    Some(which)
                };
                cx.notify();
            }));
        let row = card(p, glyph, title, trigger.into_any_element());
        if self.expanded != Some(which) {
            return row.into_any_element();
        }
        row.child(
            v_flex()
                .pb_2()
                .px_3()
                .gap_1()
                .children(
                    values
                        .into_iter()
                        .enumerate()
                        .map(|(index, (label, selected))| {
                            button(("choice-value", index), label, p, false)
                                .w_full()
                                .justify_between()
                                .children(selected.then(|| {
                                    Icon::new(I::Check).size(icon::SM).text_color(p.accent)
                                }))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.choose(which, index, window, cx)
                                }))
                        }),
                ),
        )
        .into_any_element()
    }

    fn slider_value(&self, item: Slider, look: &Look) -> (u16, u16, u16) {
        let g = look.glass();
        let value = match item {
            Slider::Opacity => self.draft.title_opacity,
            Slider::Text => return (look.text_percent, 80, 175),
            Slider::Frost => g.frost,
            Slider::Tint => g.tint,
            Slider::Refraction => g.refraction,
            Slider::Saturation => g.saturation,
            Slider::Surface => g.surface,
        };
        (u16::from(value), 0, 100)
    }

    fn set_slider(&mut self, item: Slider, value: u16, cx: &mut Context<Self>) {
        let old = self.host.resolved(&self.draft).glass();
        match item {
            Slider::Opacity => self.draft.title_opacity = value as u8,
            Slider::Text => self.draft.text_percent = Some(value),
            _ => {
                let g = self.draft.glass.get_or_insert(old);
                let field = match item {
                    Slider::Frost => &mut g.frost,
                    Slider::Tint => &mut g.tint,
                    Slider::Refraction => &mut g.refraction,
                    Slider::Saturation => &mut g.saturation,
                    _ => &mut g.surface,
                };
                *field = value as u8;
            }
        }
        cx.notify();
    }

    fn slider(
        &self,
        item: Slider,
        look: &Look,
        p: surface::Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (value, min, max) = self.slider_value(item, look);
        let fraction = (value - min) as f32 / (max - min) as f32;
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let capture = bounds.clone();
        let down = bounds.clone();
        let progress = move |x: Pixels, b: Bounds<Pixels>| {
            let room = f32::from(b.size.width).max(1.);
            let frac = (f32::from(x - b.origin.x) / room).clamp(0., 1.);
            min + (frac * (max - min) as f32).round() as u16
        };
        let track = div()
            .id(("slider", item as usize))
            .relative()
            .w(px(144.))
            .h(px(26.))
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| capture.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(px(11.))
                    .left_0()
                    .right_0()
                    .h(px(4.))
                    .rounded_full()
                    .bg(p.pressed)
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(p.accent),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(5.))
                    .left(relative(fraction))
                    .ml(px(-8.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(p.card)
                    .border(BORDER)
                    .border_color(p.border)
                    .child(
                        div()
                            .mt(px(3.))
                            .ml(px(3.))
                            .size(px(8.))
                            .rounded_full()
                            .bg(p.accent),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                    view.set_slider(item, progress(event.position.x, down.get()), cx);
                }),
            )
            .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    view.set_slider(item, progress(event.position.x, bounds.get()), cx);
                }
            }));
        h_flex()
            .gap_3()
            .child(track)
            .child(
                div()
                    .w(px(40.))
                    .text_right()
                    .text_color(p.muted)
                    .child(format!("{value}%")),
            )
            .into_any_element()
    }

    fn glass_cards(&self, look: &Look, p: surface::Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        [
            (Slider::Frost, I::Sparkles, "Frost"),
            (Slider::Tint, I::Palette, "Tint"),
            (Slider::Refraction, I::Layers, "Refraction"),
            (Slider::Saturation, I::Paintbrush, "Saturation"),
            (Slider::Surface, I::Monitor, "Surface strength"),
        ]
        .into_iter()
        .map(|(item, glyph, title)| {
            card(p, glyph, title, self.slider(item, look, p, cx)).into_any_element()
        })
        .collect()
    }
}

fn button(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    p: surface::Palette,
    primary: bool,
) -> Stateful<Div> {
    let (fill, ink, hover, pressed) = if primary {
        (
            p.accent,
            p.accent_text,
            p.accent.opacity(0.82),
            p.accent.opacity(0.70),
        )
    } else {
        (p.hover, p.text, p.pressed, p.pressed)
    };
    typography::BODY
        .apply(h_flex())
        .id(id)
        .role(Role::Button)
        .h(tokens::input::FIELD_HEIGHT)
        .px(space::LG)
        .gap_2()
        .items_center()
        .justify_center()
        .rounded(radius::SMALL)
        .border(BORDER)
        .border_color(if primary { fill } else { p.border })
        .bg(fill)
        .text_color(ink)
        .hover(|style| style.bg(hover))
        .active(|style| style.bg(pressed))
        .cursor_pointer()
        .child(title.into())
}

// Structure follows RustyFiles' MIT-licensed settings_view.rs card shell and card body.
fn card(p: surface::Palette, glyph: I, title: &'static str, control: AnyElement) -> Div {
    v_flex()
        .w_full()
        .rounded(radius::MEDIUM)
        .bg(p.hover)
        .border(BORDER)
        .border_color(p.border)
        .child(
            h_flex()
                .min_h(px(57.))
                .px(space::LG)
                .py(space::SM)
                .gap(space::LG)
                .items_center()
                .child(Icon::new(glyph).size(icon::LG).text_color(p.text))
                .child(
                    typography::BODY
                        .apply(div())
                        .min_w_0()
                        .flex_1()
                        .child(title),
                )
                .child(control),
        )
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.host.resolved(&self.draft);
        window.set_rem_size(px(16. * f32::from(look.text_percent) / 100.));
        let p = surface::Palette::from(&look);
        let glass_ready = self.glass.as_ref().is_some_and(surface::Glass::ready);
        let background = if glass_ready || self.fallback != WindowBackgroundAppearance::Opaque {
            p.window
        } else {
            Hsla { a: 1., ..p.window }
        };
        let bar = title_bar::TitleBar {
            surface: title_bar::Surface::Window {
                background: transparent_black(),
                text: p.text,
                hover: p.hover,
                pressed: p.pressed,
            },
            labels: LABELS,
            height: tokens::caption::HEIGHT,
            content: h_flex()
                .items_center()
                .gap_2()
                .child(Icon::new(I::Settings).size(icon::SM))
                .child(typography::BODY.apply(div()).child("RustyFences Settings"))
                .into_any_element(),
        };
        let nav = v_flex()
            .w(px(168.))
            .flex_shrink_0()
            .px_3()
            .pt_4()
            .gap_2()
            .children(
                [
                    (Page::Appearance, I::Palette, "Appearance"),
                    (Page::Glass, I::Sparkles, "Liquid Glass"),
                    (Page::Snapping, I::LayoutGrid, "Snapping"),
                ]
                .into_iter()
                .map(|(page, glyph, label)| {
                    h_flex()
                        .id(("page", page as usize))
                        .role(Role::Button)
                        .rounded(radius::SMALL)
                        .px_3()
                        .py_2()
                        .gap_2()
                        .cursor_pointer()
                        .bg(if self.page == page {
                            p.pressed
                        } else {
                            transparent_black()
                        })
                        .hover(|style| style.bg(p.hover))
                        .child(Icon::new(glyph).size(icon::MD))
                        .child(typography::BODY.apply(div()).child(label))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.page = page;
                            view.expanded = None;
                            view.scroll.set_offset(Point::default());
                            cx.notify();
                        }))
                }),
            );
        let status = if self.page == Page::Snapping {
            "Hold Alt while dragging to bypass snapping"
        } else if self.page == Page::Glass {
            if self.draft.glass.is_none() {
                "Following RustyFiles glass values where available"
            } else {
                "Custom glass values"
            }
        } else if self.available {
            "RustyFiles appearance is available for this profile"
        } else {
            "This profile has not published a RustyFiles appearance"
        };
        let reset = if self.page == Page::Snapping {
            button("reset-snapping", "Reset snapping", p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    view.draft.snapping = Default::default();
                    view.expanded = None;
                    cx.notify();
                },
            ))
        } else if self.page == Page::Glass {
            button("follow", "Follow RustyFiles values", p, false).on_click(cx.listener(
                |view, _, _, cx| {
                    view.draft.glass = None;
                    cx.notify();
                },
            ))
        } else {
            button("follow", "Use RustyFiles appearance", p, false)
                .on_click(cx.listener(|view, _, w, cx| view.follow(w, cx)))
        };
        let cards = if self.page == Page::Snapping {
            [
                (Choice::SnapEdges, I::Monitor, "Monitor edges"),
                (Choice::SnapFences, I::Layers, "Neighboring fences"),
                (Choice::SnapCenter, I::LayoutGrid, "Monitor center lines"),
                (
                    Choice::SnapCells,
                    I::LayoutGrid,
                    "Resize to whole rows and columns",
                ),
                (Choice::SnapDistance, I::Monitor, "Snap distance"),
                (Choice::SnapGap, I::Layers, "Gap between fences"),
            ]
            .into_iter()
            .map(|(setting, glyph, label)| self.setting_choice(setting, glyph, label, p, cx))
            .collect()
        } else if self.page == Page::Glass {
            self.glass_cards(&look, p, cx)
        } else {
            let accent = button(
                "accent",
                (if self.draft.accent.is_some() {
                    "Custom color"
                } else {
                    "Choose color…"
                })
                .to_owned(),
                p,
                false,
            )
            .on_click(cx.listener(|view, _, w, cx| {
                let look = view.host.resolved(&view.draft);
                if let Some(value) =
                    system::pick_color(HWND(surface::hwnd(w) as *mut _), look.accent())
                {
                    view.draft.accent = Some(value);
                    view.update_look(w, cx);
                }
            }));
            let font_picker = button(
                "font",
                self.draft
                    .font
                    .clone()
                    .unwrap_or_else(|| "Choose font…".into()),
                p,
                false,
            )
            .on_click(cx.listener(|view, _, w, cx| {
                let look = view.host.resolved(&view.draft);
                if let Some(value) = system::pick_font(HWND(surface::hwnd(w) as *mut _), &look.font)
                {
                    view.draft.font = Some(value);
                    view.update_look(w, cx);
                }
            }));
            vec![
                self.setting_choice(Choice::Theme, I::Palette, "Theme", p, cx),
                self.setting_choice(Choice::Material, I::Layers, "Window material", p, cx),
                card(p, I::Paintbrush, "Accent color", accent.into_any_element())
                    .into_any_element(),
                card(p, I::Type, "Interface font", font_picker.into_any_element())
                    .into_any_element(),
                card(
                    p,
                    I::Type,
                    "Text size",
                    self.slider(Slider::Text, &look, p, cx),
                )
                .into_any_element(),
                card(
                    p,
                    I::Layers,
                    "Title bar opacity",
                    self.slider(Slider::Opacity, &look, p, cx),
                )
                .into_any_element(),
                self.setting_choice(Choice::Names, I::FileText, "File names", p, cx),
                self.setting_choice(Choice::Menus, I::Rows3, "Context menu density", p, cx),
                self.setting_choice(Choice::Items, I::LayoutGrid, "Item density", p, cx),
                self.setting_choice(Choice::Motion, I::Sparkles, "Animations", p, cx),
                self.setting_choice(
                    Choice::QuickHide,
                    I::Monitor,
                    "Hide fences with a desktop double-click",
                    p,
                    cx,
                ),
            ]
        };
        let panel = v_flex()
            .id("settings-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p_4()
            .gap_2()
            .child(typography::TITLE.apply(div()).child(match self.page {
                Page::Appearance => "Appearance",
                Page::Glass => "Liquid Glass",
                Page::Snapping => "Snapping",
            }))
            .child(
                typography::BODY
                    .apply(div())
                    .text_color(p.muted)
                    .child(status),
            )
            .child(h_flex().py_2().child(reset))
            .children(cards);
        let actions = h_flex()
            .justify_end()
            .px_4()
            .py_3()
            .gap_2()
            .border_t(BORDER)
            .border_color(p.divider)
            .child(button("cancel", "Cancel", p, false).on_click(|_, w, _| w.remove_window()))
            .child(
                button("apply", "Apply", p, true)
                    .on_click(cx.listener(|view, _, w, _| view.apply(w))),
            );
        v_flex()
            .id("rustyfences-settings")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(background)
            .font(font(look.font))
            .text_color(p.text)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, _| {
                match event.keystroke.key.as_str() {
                    "escape" => window.remove_window(),
                    "enter" if event.keystroke.modifiers.control => view.apply(window),
                    _ => {}
                }
            }))
            .child(bar)
            .child(
                h_flex()
                    .items_start()
                    .flex_1()
                    .min_h_0()
                    .child(nav)
                    .child(panel.h_full()),
            )
            .child(actions)
    }
}
