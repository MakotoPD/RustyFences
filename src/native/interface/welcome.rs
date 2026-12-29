use super::{
    super::{locale::Locale, system::Look},
    glass_preview::GlassPreview,
    settings::{SettingsEvent, SettingsTool, button},
    surface::{self, DesktopShade, Palette, WelcomeWallpaper},
};
use gpui::*;
use rf_ui::{
    FluentBuilder, Icon, IconName as I, h_flex,
    tokens::{icon, radius, typography},
    v_flex,
};
use rustyfences::{
    layout::{Appearance, Material, Theme},
    organize::DesktopGroup,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, mpsc::Sender},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    Keep,
    EmptyFence,
    Organize,
}

#[derive(Clone, Copy)]
pub struct Selection {
    pub theme: Theme,
    pub material: Material,
    pub(crate) start: Start,
}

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
    (Material::Solid, "Solid"),
    (Material::Glass, "Mica"),
    (Material::MicaAlt, "Mica Alt"),
];

const STARTS: [(Start, &str); 3] = [
    (Start::Keep, "Keep desktop as it is"),
    (Start::EmptyFence, "Start with an empty fence"),
    (Start::Organize, "Group files automatically"),
];

const SAMPLE_ICONS: [I; 7] = [
    I::Play,
    I::AppWindow,
    I::FileText,
    I::Image,
    I::Folder,
    I::FolderOpen,
    I::Archive,
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    Theme,
    Material,
    Desktop,
}

impl Step {
    const ALL: [Self; 4] = [Self::Welcome, Self::Theme, Self::Material, Self::Desktop];

    fn title(self) -> &'static str {
        match self {
            Self::Welcome => "Welcome to RustyFences",
            Self::Theme => "Theme",
            Self::Material => "Window material",
            Self::Desktop => "Organize your desktop",
        }
    }
}

struct Welcome {
    host: Look,
    appearance: Appearance,
    selection: Selection,
    step: Step,
    logo: Option<Arc<RenderImage>>,
    wallpaper: Option<Rc<WelcomeWallpaper>>,
    glass_preview: Rc<RefCell<GlassPreview>>,
    shade: Option<DesktopShade>,
    preview_revision: usize,
    focus: FocusHandle,
    launch: Option<Launch>,
}

#[derive(Clone)]
pub(super) enum Launch {
    FirstRun(Sender<SettingsEvent>),
    Replay(Sender<SettingsEvent>),
}

impl Launch {
    fn finish(self, selection: Option<Selection>) {
        if let Self::FirstRun(reply) = self {
            let _ = reply.send(SettingsEvent::Welcome(selection));
        }
    }
}

struct WelcomeWindow(WindowHandle<Welcome>);

impl Global for WelcomeWindow {}

pub(super) fn show(app: &mut App, host: Look, appearance: Appearance, launch: Launch) {
    if let Some(handle) = app.try_global::<WelcomeWindow>().map(|window| window.0)
        && handle
            .update(app, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let Some(display) = app.primary_display() else {
        launch.finish(None);
        return;
    };
    let screen = display.visible_bounds().size;
    let bounds = Bounds::centered(
        Some(display.id()),
        size(screen.width.min(px(680.)), screen.height.min(px(424.))),
        app,
    );
    let failed = launch.clone();
    let opened = app.open_window_sync(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: Some(display.id()),
            kind: WindowKind::PopUp,
            is_resizable: false,
            is_minimizable: false,
            is_movable: false,
            titlebar: None,
            ..Default::default()
        },
        move |window, cx| {
            let look = host.resolved(&appearance);
            window.set_window_title(look.locale().text("Welcome to RustyFences"));
            surface::style(surface::hwnd(window), look.dark(), false);
            let shade = DesktopShade::behind(window);
            cx.new(|cx| {
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                Welcome {
                    host,
                    selection: Selection {
                        theme: appearance.theme,
                        material: appearance.material,
                        start: Start::Keep,
                    },
                    appearance,
                    step: Step::Welcome,
                    logo: surface::app_icon(),
                    wallpaper: surface::welcome_wallpaper().map(Rc::new),
                    glass_preview: Rc::default(),
                    shade,
                    preview_revision: 0,
                    focus,
                    launch: Some(launch),
                }
            })
        },
    );
    match opened {
        Ok(handle) => app.set_global(WelcomeWindow(handle)),
        Err(_) => failed.finish(None),
    }
}

impl Drop for Welcome {
    fn drop(&mut self) {
        if let Some(launch) = self.launch.take() {
            launch.finish(None);
        }
    }
}

impl Welcome {
    fn set_step(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        self.refresh_preview(cx);
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_revision = self.preview_revision.wrapping_add(1);
        cx.notify();
    }

    fn finish(&mut self, window: &mut Window) {
        if let Some(launch) = self.launch.take() {
            launch.finish(Some(self.selection));
        }
        self.close(window);
    }

    fn review_desktop_groups(&mut self, window: &mut Window) {
        if let Some(Launch::Replay(reply)) = self.launch.take() {
            self.close(window);
            let _ = reply.send(SettingsEvent::Tool(SettingsTool::OrganizeDesktop));
        }
    }

    fn close(&mut self, window: &mut Window) {
        self.shade.take();
        window.remove_window();
    }

    fn preview(&self, look: &Look, p: Palette, locale: Locale) -> AnyElement {
        let material = look.material(self.selection.material);
        let base = Hsla { a: 1., ..p.window };
        let glass = look.glass();
        let tint = match material {
            Material::LiquidGlass => {
                let tint = f32::from(glass.tint.min(100)) / 100.0;
                let surface = f32::from(glass.surface.min(100)) / 100.0;
                base.opacity(if look.dark() {
                    0.20 + 0.18 * tint + 0.10 * surface
                } else {
                    0.43 + 0.22 * tint + 0.12 * surface
                })
            }
            Material::Blur => base.opacity(if look.dark() { 0.53 } else { 0.71 }),
            Material::Glass => base.opacity(0.84),
            Material::MicaAlt => base.blend(p.accent.opacity(0.21)).opacity(0.94),
            _ => base,
        };
        let preview_bounds = Rc::new(Cell::new(Bounds::default()));
        let tile = |glyph, name, fill: Option<Hsla>| {
            v_flex()
                .flex_1()
                .min_w_0()
                .h(px(60.))
                .justify_center()
                .items_center()
                .gap_1()
                .rounded(radius::SMALL)
                .text_color(if fill.is_some() { p.text } else { white() })
                .when_some(fill, |tile, color| {
                    tile.bg(color).border_1().border_color(p.border)
                })
                .child(Icon::new(glyph).size(icon::MD))
                .child(
                    typography::BODY
                        .apply(div())
                        .max_w_full()
                        .px_1()
                        .truncate()
                        .child(locale.text(name)),
                )
        };
        let display = match (self.step, self.selection.start) {
            (Step::Desktop, Start::Keep | Start::Organize) => {
                let fill = (self.selection.start == Start::Organize).then_some(tint);
                let items = |range: std::ops::Range<usize>| {
                    h_flex().gap_2().children(range.map(|index| {
                        tile(SAMPLE_ICONS[index], DesktopGroup::ALL[index].title(), fill)
                    }))
                };
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(items(0..4))
                    .child(items(4..7))
            }
            (step, start) => {
                let empty = step == Step::Desktop && start == Start::EmptyFence;
                let wallpaper = self.wallpaper.as_ref().and_then(|wallpaper| {
                    match material {
                        Material::LiquidGlass => Some(&wallpaper.sharp),
                        Material::Blur => Some(&wallpaper.frosted),
                        Material::Glass | Material::MicaAlt => Some(&wallpaper.diffuse),
                        _ => None,
                    }
                    .cloned()
                });
                let sample_bounds = preview_bounds.clone();
                let optics = self.glass_preview.clone();
                let glass_wallpaper = self
                    .wallpaper
                    .clone()
                    .filter(|_| material == Material::LiquidGlass);
                v_flex()
                    .w(px(332.))
                    .max_w_full()
                    .rounded(radius::MEDIUM)
                    .border_1()
                    .border_color(rgba(0xffffff45))
                    .relative()
                    .text_color(p.text)
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                let preview = sample_bounds.get();
                                if let Some(wallpaper) = glass_wallpaper
                                    && let Some(image) = optics.borrow_mut().image(
                                        preview.size,
                                        bounds.size,
                                        window.scale_factor(),
                                        tint.into(),
                                        glass,
                                        &wallpaper,
                                    )
                                    && window
                                        .paint_image(
                                            bounds,
                                            bounds,
                                            radius::MEDIUM.into(),
                                            image,
                                            0,
                                            false,
                                        )
                                        .is_ok()
                                {
                                    return;
                                }
                                if let Some(wallpaper) = wallpaper {
                                    paint_wallpaper(window, bounds, preview, wallpaper);
                                }
                                window.paint_quad(fill(bounds, tint).corner_radii(radius::MEDIUM));
                            },
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .child(
                        typography::BODY
                            .apply(h_flex())
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded_t(radius::MEDIUM)
                            .bg(p.hover)
                            .child(Icon::new(I::LayoutGrid).size(icon::SM))
                            .child(locale.text(if empty {
                                "Empty fence"
                            } else {
                                "Files and documents"
                            })),
                    )
                    .child(h_flex().min_h(px(68.)).px_2().gap_2().when(!empty, |row| {
                        row.children((2..5).map(|index| {
                            tile(SAMPLE_ICONS[index], DesktopGroup::ALL[index].title(), None)
                                .text_color(p.text)
                        }))
                    }))
            }
        };
        let preview = v_flex()
            .relative()
            .h(px(164.))
            .justify_center()
            .items_center()
            .px_4()
            .rounded(radius::MEDIUM)
            .overflow_hidden()
            .bg(rgb(0x244163))
            .when_some(self.wallpaper.as_ref(), |preview, wallpaper| {
                let image = wallpaper.sharp.clone();
                preview
                    .child(
                        canvas(
                            move |bounds, _, _| preview_bounds.set(bounds),
                            move |bounds, _, window, _| {
                                paint_wallpaper(window, bounds, bounds, image)
                            },
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full()
                            .bg(rgba(0x00000022)),
                    )
            });
        if look.animations() {
            preview
                .child(
                    display.with_animation(
                        ("welcome-preview", self.preview_revision),
                        Animation::new(Duration::from_millis(240))
                            .with_easing(|t| 1. - (1. - t).powi(3)),
                        |preview, t| {
                            preview
                                .opacity(0.58 + 0.42 * t)
                                .relative()
                                .top(px(8. * (1. - t)))
                        },
                    ),
                )
                .into_any_element()
        } else {
            preview.child(display.relative()).into_any_element()
        }
    }

    fn options<T: Copy + PartialEq + 'static>(
        &self,
        values: &[(T, &'static str)],
        selected: T,
        choose: impl Fn(&mut Selection, T) + Copy + 'static,
        p: Palette,
        locale: Locale,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .flex_wrap()
            .gap_2()
            .children(values.iter().enumerate().map(|(index, &(value, label))| {
                button(
                    ("welcome-option", index),
                    locale.text(label),
                    p,
                    value == selected,
                )
                .tab_index(0)
                .on_click(cx.listener(move |view, _, _, cx| {
                    choose(&mut view.selection, value);
                    view.refresh_preview(cx);
                }))
            }))
    }
}

fn paint_wallpaper(
    window: &mut Window,
    clip: Bounds<Pixels>,
    area: Bounds<Pixels>,
    wallpaper: Arc<RenderImage>,
) {
    let image_bounds = ObjectFit::Cover.get_bounds(area, wallpaper.size(0));
    let _ = window.paint_image(
        clip,
        image_bounds,
        radius::MEDIUM.into(),
        wallpaper,
        0,
        false,
    );
}

impl Render for Welcome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = self.host.resolved(&Appearance {
            theme: self.selection.theme,
            material: self.selection.material,
            ..self.appearance.clone()
        });
        let preview_only = matches!(self.launch, Some(Launch::Replay(_)));
        let review_files =
            preview_only && self.step == Step::Desktop && self.selection.start == Start::Organize;
        let p = Palette::from(&look);
        let locale = look.locale();
        let tr = |label: &'static str| locale.text(label);
        let selection = self.selection;
        let current = self.step as usize;
        let heading = |step: Step| {
            typography::TITLE
                .apply(div())
                .text_size(px(23.))
                .child(tr(step.title()))
        };
        let section = if self.step == Step::Welcome {
            v_flex()
                .h(px(284.))
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    div()
                        .size(px(76.))
                        .mb_2()
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(if let Some(logo) = &self.logo {
                            img(logo.clone()).size_full().into_any_element()
                        } else {
                            Icon::new(I::LayoutGrid).size(px(38.)).into_any_element()
                        }),
                )
                .child(heading(self.step))
                .child(
                    typography::BODY
                        .apply(div())
                        .max_w(px(400.))
                        .text_center()
                        .text_color(p.muted)
                        .child(tr(if preview_only {
                            "Your settings and fences stay as they are."
                        } else {
                            "Set up your fences and choose how to organize your desktop."
                        })),
                )
        } else {
            let options = match self.step {
                Step::Theme => self.options(
                    &THEMES,
                    selection.theme,
                    |s, value| s.theme = value,
                    p,
                    locale,
                    cx,
                ),
                Step::Material => self.options(
                    &MATERIALS,
                    selection.material,
                    |s, value| s.material = value,
                    p,
                    locale,
                    cx,
                ),
                Step::Desktop => self.options(
                    &STARTS,
                    selection.start,
                    |s, value| s.start = value,
                    p,
                    locale,
                    cx,
                ),
                Step::Welcome => unreachable!(),
            };
            let hint = match self.step {
                Step::Theme => "Choose the colors used by your fences.",
                Step::Material => "Choose how much of the wallpaper shows through.",
                Step::Desktop if preview_only => "This preview uses sample files.",
                Step::Desktop => "Groups keep files in their original locations.",
                Step::Welcome => unreachable!(),
            };
            v_flex()
                .min_h(px(284.))
                .gap_3()
                .child(heading(self.step))
                .child(
                    typography::BODY
                        .apply(div())
                        .text_color(p.muted)
                        .child(tr(hint)),
                )
                .child(self.preview(&look, p, locale))
                .child(options)
        };
        let next = if let Some(&next_step) = Step::ALL.get(current + 1) {
            button("welcome-next", tr("Continue"), p, true)
                .tab_index(0)
                .on_click(cx.listener(move |view, _, _, cx| view.set_step(next_step, cx)))
        } else {
            button(
                "welcome-finish",
                tr(if preview_only {
                    "Close"
                } else {
                    "Finish setup"
                }),
                p,
                true,
            )
            .tab_index(0)
            .on_click(cx.listener(|view, _, window, _| view.finish(window)))
        };
        v_flex()
            .id("welcome")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(|view, key: &KeyDownEvent, window, cx| {
                if key.keystroke.key == "escape" {
                    view.close(window);
                    cx.stop_propagation();
                }
            }))
            .child(
                v_flex()
                    .id("welcome-dialog")
                    .size_full()
                    .overflow_y_scroll()
                    .px_6()
                    .py_5()
                    .gap_4()
                    .bg(Hsla { a: 1., ..p.window })
                    .font(font(look.font))
                    .text_color(p.text)
                    .child(
                        h_flex()
                            .gap_1()
                            .children(Step::ALL.into_iter().enumerate().map(|(index, _)| {
                                div().flex_1().h(px(3.)).rounded_full().bg(
                                    match index.cmp(&current) {
                                        std::cmp::Ordering::Less => p.accent.opacity(0.5),
                                        std::cmp::Ordering::Equal => p.accent,
                                        std::cmp::Ordering::Greater => p.divider,
                                    },
                                )
                            })),
                    )
                    .child(section)
                    .child(
                        h_flex()
                            .justify_between()
                            .border_t_1()
                            .border_color(p.divider)
                            .pt_3()
                            .children((!preview_only || current + 1 < Step::ALL.len()).then(|| {
                                button(
                                    "welcome-skip",
                                    tr(if preview_only { "Close" } else { "Skip setup" }),
                                    p,
                                    false,
                                )
                                .tab_index(0)
                                .on_click(cx.listener(|view, _, window, _| view.close(window)))
                            }))
                            .children(review_files.then(|| {
                                button(
                                    "welcome-organize-desktop",
                                    tr("Organize desktop files"),
                                    p,
                                    false,
                                )
                                .tab_index(0)
                                .on_click(cx.listener(
                                    |view, _, window, _| {
                                        view.review_desktop_groups(window);
                                    },
                                ))
                            }))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .ml_auto()
                                    .children(current.checked_sub(1).map(|index| {
                                        button("welcome-back", tr("Back"), p, false)
                                            .tab_index(0)
                                            .on_click(cx.listener(move |view, _, _, cx| {
                                                view.set_step(Step::ALL[index], cx);
                                            }))
                                    }))
                                    .child(next),
                            ),
                    ),
            )
    }
}
