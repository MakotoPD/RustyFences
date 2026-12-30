use super::*;
use std::fs;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::Ole::{
    DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, OleInitialize,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW,
    DESKTOP_ENUMERATE, DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, SetThreadDesktop,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

fn wait_for_items(app: &mut App, hwnd: HWND, expected: usize) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        app.tick().unwrap();
        let scene = window::scene(hwnd).expect("live test fence");
        if scene.paths.len() == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected {expected} items, got {} with status {:?}",
            scene.paths.len(),
            scene.note,
        );
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn drop_on_collapsed_group(app: &mut App, directory: &Path) {
    let folder = directory.join("badges");
    let other_folder = directory.join("Denalify-Theme-Sync-Windows-x64");
    let shortcut = directory.join("The Witcher 3.lnk");
    fs::create_dir(&folder).unwrap();
    fs::create_dir(&other_folder).unwrap();
    let destination = system::wide(&folder);
    let link_path = system::wide(&shortcut);
    // SAFETY: The private desktop thread has initialized OLE and both path strings are terminated.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(PCWSTR(destination.as_ptr())).unwrap();
        link.cast::<IPersistFile>()
            .unwrap()
            .Save(PCWSTR(link_path.as_ptr()), true)
            .unwrap();
    }
    let id = app.next_fence_id();
    app.append_zone(
        id.clone(),
        "Docked group".into(),
        Bounds {
            x: 100,
            y: 120,
            width: 340,
            height: 220,
        },
        Some(Edge::Right),
        ZoneContent::Group { items: Vec::new() },
    );
    app.add_panel(&id).unwrap();
    let panel = app.panels.last().unwrap();
    let hwnd = panel.hwnd;
    assert_eq!(window::scene(hwnd).unwrap().compact, Some(Edge::Right));
    let point = POINTL {
        x: panel.shown.x + 5,
        y: panel.shown.y + 20,
    };
    let items = [folder.clone(), other_folder.clone(), shortcut.clone()];
    let data = window::shell_file_data(&items).unwrap().unwrap();
    let target = window::drop_target(hwnd);
    let offered = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    // SAFETY: Exercise the same COM callbacks as the registered target on this private desktop.
    // The test owns the live fence, Shell data object and writable effect values.
    unsafe {
        let mut effect = offered;
        target
            .DragEnter(&data, MK_LBUTTON, point, &mut effect)
            .unwrap();
        assert_eq!(
            effect, DROPEFFECT_LINK,
            "the collapsed group should accept desktop items"
        );
        let mut effect = offered;
        target
            .Drop(&data, MODIFIERKEYS_FLAGS(0), point, &mut effect)
            .unwrap();
        assert_eq!(effect, DROPEFFECT_LINK);
    }
    while let Some(event) = window::next() {
        app.handle(event).unwrap();
    }
    let layout = system::load(&app.path).unwrap();
    let ZoneContent::Group { items: saved } = &layout.zone(&id).unwrap().content else {
        panic!("expected a group");
    };
    assert_eq!(saved.len(), items.len());
    for path in items {
        assert!(
            saved
                .iter()
                .any(|entry| paths::key(entry) == paths::key(&path))
        );
        assert!(path.exists());
    }
    fs::remove_file(shortcut).unwrap();
    fs::remove_dir(other_folder).unwrap();
    fs::remove_dir(folder).unwrap();
}
#[test]
fn native_fences_draw_dock_and_persist_on_an_isolated_windows_desktop() {
    let name = format!("RustyFencesTest-{}", std::process::id());
    let name_wide = system::wide(&name);
    // SAFETY: Create a private desktop for the test without switching the visible desktop.
    let desktop = unsafe {
        CreateDesktopW(
            PCWSTR(name_wide.as_ptr()),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            DESKTOP_CREATEMENU.0
                | DESKTOP_CREATEWINDOW.0
                | DESKTOP_ENUMERATE.0
                | DESKTOP_READOBJECTS.0
                | DESKTOP_WRITEOBJECTS.0,
            None,
        )
    }
    .expect("create isolated Windows desktop");
    let handle = desktop.0 as usize;
    let result = std::thread::spawn(move || {
        // SAFETY: This fresh thread has not opened any windows or installed hooks. The caller
        // keeps the private desktop open until the thread exits.
        unsafe {
            SetThreadDesktop(windows::Win32::System::StationsAndDesktops::HDESK(
                handle as *mut _,
            ))
            .unwrap();
            OleInitialize(None).unwrap();
        }
        let _ole = Ole;
        let class = system::wide(&name);
        window::register(&class).unwrap();
        let ctrl = window::controller(&class).unwrap();
        let cover = window::controller(&class).unwrap();
        system::place(cover, system::virtual_screen());
        // SAFETY: The test creates and owns this cover on the private desktop.
        unsafe {
            SetPropW(cover, w!("rustyfiles.DesktopCover"), Some(HANDLE(cover.0))).unwrap();
            let _ = ShowWindow(cover, SW_SHOWNOACTIVATE);
        }
        let directory = paths::long_path(&std::env::temp_dir()).join(&name);
        fs::create_dir_all(&directory).unwrap();
        let file = directory.join("layout.json");
        let mut app = App::new(
            ctrl,
            file.clone(),
            Layout::default(),
            Look::default(),
            system::LookFile::new(),
        );

        assert!(window::send(ctrl, Command::Create(POINT { x: 90, y: 100 })));
        app.handle(window::next().unwrap()).unwrap();
        assert_eq!(app.panels.len(), 1);
        let first = app.panels[0].hwnd;
        assert!(glass::has_frame(first), "first frame submitted before returning to the pump");
        assert!(window::scene(first).unwrap().tabs[0].image.is_none());
        let source = directory.join("test-file.txt");
        fs::write(&source, "a file in the test profile").unwrap();
        let data = window::shell_file_data(std::slice::from_ref(&source)).unwrap().unwrap();
        let paths = window::file_paths(&data).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(fs::canonicalize(&paths[0]).unwrap(), fs::canonicalize(&source).unwrap());
        drop(data);
        let alias = fs::canonicalize(&source).unwrap();
        let hard_link = directory.join("same content entry.txt");
        fs::hard_link(&source, &hard_link).unwrap();
        app.handle(Event::Drop(first, None, vec![source.clone(), alias, hard_link.clone()]))
            .unwrap();
        assert!(matches!(&app.layout.zones[0].content, ZoneContent::Group { items } if items == std::slice::from_ref(&source)));
        fs::remove_file(hard_link).unwrap();
        // SAFETY: Both windows are owned by this test thread. Query and change only their z-order.
        unsafe {
            assert_eq!(GetWindow(first, GW_HWNDNEXT).unwrap(), cover);
            let _ = ShowWindow(first, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(first).as_bool());
        }
        window::desktop_order_changed(ctrl);
        window::desktop_order_changed(ctrl);
        let event = window::next().expect("desktop order event");
        assert!(matches!(event, Event::DesktopOrder));
        assert!(window::next().is_none(), "duplicate desktop order events coalesce");
        app.handle(event).unwrap();
        // SAFETY: The test window is live and GetWindow/IsIconic only inspect state.
        unsafe {
            assert!(!IsIconic(first).as_bool());
            assert_eq!(GetWindow(first, GW_HWNDNEXT).unwrap(), cover);
        }
        // SAFETY: WM_PAINT has no pointer arguments and the fence is owned by this thread.
        unsafe {
            SendMessageW(first, WM_PAINT, None, None);
        }
        app.handle(Event::Command(Command::Draw)).unwrap();
        let drawing = app.drawing.as_ref().unwrap();
        let area = system::work_for(app.panels[0].full);
        let overlay = drawing.hwnd;
        let x = area.x - drawing.area.x + 450;
        let y = area.y - drawing.area.y;
        app.handle(Event::Press(overlay, POINT { x, y })).unwrap();
        app.handle(Event::Move(
            overlay,
            POINT {
                x: x + 250,
                y: y + 180,
            },
        ))
        .unwrap();
        assert!(window::DRAW_BOX.get().is_some());
        app.handle(Event::Release(
            overlay,
            POINT {
                x: x + 250,
                y: y + 180,
            },
        ))
        .unwrap();
        assert!(app.drawing.is_none());
        assert_eq!(app.panels.len(), 2);

        let appearance = Appearance {
            material: Material::Solid,
            title_opacity: 25,
            animations: Some(true),
            ..Appearance::default()
        };
        app.apply_appearance(appearance.clone()).unwrap();
        let now = Instant::now();
        app.tick_panels(now, 0.016, POINT::default(), HWND::default(), false);
        for panel in &app.panels {
            assert_eq!(window::scene(panel.hwnd).unwrap().title_opacity, 25);
            assert_eq!(panel.material.map(|(material, _)| material), Some(Material::Solid));
        }
        assert_eq!(system::load(&file).unwrap().appearance(), appearance);

        let panel = &app.panels[1];
        assert_eq!(panel.edge, Some(Edge::Top));
        assert!(panel.shown.height < panel.full.height);
        let (second, collapsed, expanded) = (panel.hwnd, panel.shown, panel.full);
        let p = POINT {
            x: collapsed.x + 2,
            y: collapsed.y + 2,
        };
        let now = Instant::now();
        app.tick_panels(now, 0.2, p, HWND::default(), false);
        assert_eq!(app.panels[1].shown, collapsed);
        app.tick_panels(now, 0.2, p, second, false);
        assert_eq!(app.panels[1].shown, collapsed);
        let now = now + Duration::from_millis(150);
        app.tick_panels(now, 0.10, p, second, false);
        assert!((collapsed.height..expanded.height).contains(&app.panels[1].shown.height));
        app.tick_panels(now + Duration::from_millis(190), 0.19, p, second, false);
        assert_eq!(app.panels[1].shown, expanded);
        assert_eq!(view::client(second).height, expanded.height);
        let now = now + Duration::from_millis(200);
        app.tick_panels(now, 0.05, p, HWND::default(), false);
        app.tick_panels(
            now + Duration::from_millis(290),
            0.29,
            p,
            HWND::default(),
            false,
        );
        assert_eq!(app.panels[1].shown, collapsed);

        app.action(second, Action::Roll).unwrap();
        let now = now + Duration::from_millis(500);
        app.tick_panels(now, 0.29, p, HWND::default(), false);
        assert_eq!(app.panels[1].shown, expanded);
        assert!(system::load(&file).unwrap().zones[1].dock_open);
        app.action(second, Action::Roll).unwrap();
        app.tick_panels(now + Duration::from_millis(290), 0.29, p, HWND::default(), false);
        assert_eq!(app.panels[1].shown, collapsed);

        let target = app.panels[1].id.clone();
        app.action(first, Action::Merge(target.clone())).unwrap();
        assert_eq!(app.panels.len(), 1);
        app.action(second, Action::Names(Some(false))).unwrap();
        let saved = system::load(&file).unwrap();
        assert_eq!(saved.stacks.len(), 1);
        let active = &saved.stacks[0].active;
        app.action(second, Action::Tab(target.clone())).unwrap();
        let changed = window::scene(second).unwrap();
        assert_eq!(changed.tabs[changed.active].id, target);
        let mut previous_tab = (*changed).clone();
        previous_tab.compact = None;
        previous_tab.pill_shift.set(None);
        previous_tab.active = (changed.active + 1) % changed.tabs.len();
        let mut next_tab = previous_tab.clone();
        next_tab.active = changed.active;
        let from = previous_tab.active_pill(expanded.width).unwrap();
        let to = next_tab.active_pill(expanded.width).unwrap();
        assert_ne!(from, to);
        assert_eq!(previous_tab.title_caption(expanded.width).y, next_tab.title_caption(expanded.width).y);
        next_tab.follow_tab(&previous_tab, expanded.width);
        assert_eq!(next_tab.active_pill(expanded.width), Some(from));
        assert!(next_tab.advance_tab(0.06, true));
        let moving = next_tab.active_pill(expanded.width).unwrap();
        assert_ne!(moving, from);
        assert_ne!(moving, to);
        assert!(next_tab.advance_tab(0.10, true));
        assert_eq!(next_tab.active_pill(expanded.width), Some(to));
        app.action(second, Action::Tab(active.clone())).unwrap();
        assert_eq!(saved.zone(active).unwrap().style.show_names, Some(false));
        assert!(!window::scene(second).unwrap().show_names);
        assert_eq!(fs::read_to_string(&source).unwrap(), "a file in the test profile");
        let drop_at = POINT { x: expanded.right() + 70, y: expanded.bottom() + 70 };
        app.drag = Some(Drag {
            hwnd: second,
            start: p,
            base: expanded,
            resize: false,
            tab: Some(target.clone()),
            moved: true,
            companions: Vec::new(),
        });
        app.finish_drag(drop_at, true).unwrap();
        assert!(system::load(&file).unwrap().stacks.is_empty());
        assert_eq!(app.panels.len(), 2);
        assert_eq!(app.layout.zone(&target).unwrap().dock, None);
        assert_eq!(app.layout.zone(active).unwrap().bounds, expanded);

        app.action(
            app.panels.iter().find(|panel| &panel.id == active).unwrap().hwnd,
            Action::MoveReferences {
                target: target.clone(),
                paths: vec![source.clone()],
            },
        )
        .unwrap();
        let saved = system::load(&file).unwrap();
        assert!(matches!(&saved.zone(&target).unwrap().content, ZoneContent::Group { items } if items == std::slice::from_ref(&source)));
        assert!(matches!(&saved.zone(active).unwrap().content, ZoneContent::Group { items } if items.is_empty()));
        assert!(source.is_file());

        let nested = directory.join("scratch");
        fs::create_dir(&nested).unwrap();
        let preview = nested.join("scan-me.PDF");
        fs::write(&preview, b"An isolated scan fixture").unwrap();
        let found = organize::scan(&Source::Smart(SmartSearch {
            root: directory.clone(),
            recursive: true,
            limit: 200,
            filter: Filter {
                extensions: vec!["pdf".into()],
                ..Filter::default()
            },
        }, false))
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, preview);

        app.new_zone(
            POINT { x: 120, y: 120 },
            None,
            ZoneContent::Folder { path: directory.clone() },
            Some("Test portal".into()),
            true,
        )
        .unwrap();
        let portal = app.panels.last().unwrap();
        let (portal_id, portal_window) = (portal.id.clone(), portal.hwnd);
        let root = window::scene(portal_window).unwrap();
        let portal_bounds = view::client(portal_window);
        let nav_y = px(HEADER + 15, root.dpi) as i32;
        for x in [18, 44, 70] {
            assert!(matches!(root.hit(portal_bounds, px(x, root.dpi) as i32, nav_y), Hit::PortalBar));
        }
        app.action(portal_window, Action::Open(nested.clone())).unwrap();
        assert_eq!(app.portals[&portal_id].path(), nested);
        wait_for_items(&mut app, portal_window, 1);
        let nested_scene = window::scene(portal_window).unwrap();
        assert!(matches!(nested_scene.hit(portal_bounds, px(18, root.dpi) as i32, nav_y), Hit::Back));
        assert!(matches!(nested_scene.hit(portal_bounds, px(44, root.dpi) as i32, nav_y), Hit::PortalBar));
        assert!(matches!(nested_scene.hit(portal_bounds, px(70, root.dpi) as i32, nav_y), Hit::Up));
        assert_eq!(root.viewport(portal_bounds).y, nested_scene.viewport(portal_bounds).y);
        app.layout.zone_mut(&portal_id).unwrap().style.item_view = ItemView::Details;
        app.draw(app.index(portal_window).unwrap());
        let subfolder = nested.join("folder-without-size");
        fs::create_dir(&subfolder).unwrap();
        wait_for_items(&mut app, portal_window, 2);
        let scene = window::scene(portal_window).unwrap();
        let folder_index = scene.paths.iter().position(|path| path == &subfolder).unwrap();
        assert!(scene.details[folder_index].size.is_empty());
        // SAFETY: This test thread owns the fence. WM_PAINT carries no buffer or borrowed data.
        unsafe { SendMessageW(portal_window, WM_PAINT, None, None); }
        fs::remove_dir(&subfolder).unwrap();
        wait_for_items(&mut app, portal_window, 1);
        app.layout.zone_mut(&portal_id).unwrap().style.item_view = ItemView::Grid;
        app.draw(app.index(portal_window).unwrap());
        let changed_file = nested.join("changed-outside-rustyfences.txt");
        fs::write(&changed_file, "watcher fixture").unwrap();
        wait_for_items(&mut app, portal_window, 2);
        fs::remove_file(&changed_file).unwrap();
        wait_for_items(&mut app, portal_window, 1);
        app.action(portal_window, Action::Navigate(Navigate::Back)).unwrap();
        assert_eq!(app.portals[&portal_id].path(), directory);
        app.action(portal_window, Action::Navigate(Navigate::Forward)).unwrap();
        assert_eq!(app.portals[&portal_id].path(), nested);
        app.undo().unwrap();
        assert!(system::load(&file).unwrap().zone(&portal_id).is_none());
        app.redo().unwrap();
        assert!(system::load(&file).unwrap().zone(&portal_id).is_some());

        let keep = app.panels.iter().find(|panel| panel.id == portal_id).unwrap().hwnd;
        let hide = app.panels.iter().find(|panel| panel.id == target).unwrap().hwnd;
        app.action(keep, Action::Rename).unwrap();
        let popup = app.editor.as_ref().unwrap().popup;
        // SAFETY: The popup owns exactly one live EDIT control on this test thread.
        unsafe {
            let edit = GetWindow(popup, GW_CHILD).unwrap();
            let value = system::wide("Renamed inline");
            SetWindowTextW(edit, PCWSTR(value.as_ptr())).unwrap();
        }
        app.handle(Event::FinishName(popup, true)).unwrap();
        assert_eq!(system::load(&file).unwrap().zone(&portal_id).unwrap().title, "Renamed inline");

        let panel = app.panels.iter().find(|panel| panel.hwnd == keep).unwrap();
        let full = panel.full;
        let start = POINT { x: full.right() - 3, y: full.bottom() - 3 };
        app.drag = Some(Drag {
            hwnd: keep, start, base: full, resize: true, tab: None, moved: false,
            companions: Vec::new(),
        });
        app.drag_to(POINT { x: start.x + 82, y: start.y + 38 });
        assert!(view::client(keep).width > full.width);
        assert_eq!(system::load(&file).unwrap().zone(&portal_id).unwrap().bounds, full);
        app.finish_drag(start, false).unwrap();
        assert_eq!(view::client(keep).width, full.width);

        app.action(keep, Action::KeepVisible).unwrap();
        app.set_hidden(true);
        // SAFETY: Both handles belong to live windows on this private desktop.
        unsafe {
            assert!(IsWindowVisible(keep).as_bool());
            assert!(!IsWindowVisible(hide).as_bool());
        }
        app.set_hidden(false);
        // SAFETY: The same test fence remains live and is visible again.
        assert!(unsafe { IsWindowVisible(hide) }.as_bool());

        let fixtures = (0..20).map(|i| directory.join(format!("Scroll-{i}.txt"))).collect();
        app.handle(Event::Drop(hide, None, fixtures)).unwrap();
        app.action(hide, Action::View(ItemView::List)).unwrap();
        let scroll_id = app.active(&app.panels[app.index(hide).unwrap()].id);
        let expected = match &app.layout.zone(scroll_id).unwrap().content {
            ZoneContent::Group { items } => items.len(),
            _ => panic!("a group holds the scroll fixtures"),
        };
        wait_for_items(&mut app, hide, expected);
        let panel = &app.panels[app.index(hide).unwrap()];
        let bounds = view::client(hide);
        let x = px(20, panel.dpi) as i32;
        let y = px(45, panel.dpi) as i32;
        let point = POINT { x: panel.shown.x + x, y: panel.shown.y + y };
        let now = Instant::now();
        let scene = window::scene(hide).unwrap();
        assert!(!scene.scroll.get().visible);
        assert!(scene.scrollbar(bounds).is_some());
        app.tick_panels(now, 0., point, hide, false);
        let scene = window::scene(hide).unwrap();
        assert!(scene.scroll.get().visible);
        assert!(matches!(scene.hit(bounds, x, y), Hit::Item(0)));
        app.tick_panels(now + Duration::from_millis(16), 0.016, point, hide, false);
        assert!((1..255).contains(&scene.scroll.get().opacity));
        let item = POINT { x, y };
        app.press(hide, item);
        assert_eq!(scene.selected_paths(), vec![scene.paths[0].clone()]);
        app.handle(Event::Release(hide, item)).unwrap();
        app.handle(Event::Key(hide, window::Key::MoveSelection(
            windows::Win32::UI::Input::KeyboardAndMouse::VK_DOWN,
            Modifiers { ctrl: false, shift: true },
        ))).unwrap();
        assert_eq!(scene.selected_paths(), scene.paths[..2]);
        app.handle(Event::Key(hide, window::Key::SelectAll)).unwrap();
        assert_eq!(scene.selected_paths(), scene.paths);
        app.handle(Event::Key(hide, window::Key::Escape)).unwrap();
        assert!(scene.selected_paths().is_empty());
        app.press(hide, POINT { x: 2, y });
        app.move_marquee(hide, POINT { x: x + 5, y: y + px(42, scene.dpi) as i32 });
        assert!(scene.selection.borrow().marquee.is_some());
        assert!(scene.selected_paths().len() >= 2);
        app.end_marquee(hide);
        app.handle(Event::Key(hide, window::Key::Escape)).unwrap();
        for ch in "Scroll-19".encode_utf16() {
            app.handle(Event::Character(hide, ch)).unwrap();
        }
        let filtered = window::scene(hide).unwrap();
        assert_eq!(filtered.paths, vec![directory.join("Scroll-19.txt")]);
        assert_eq!(filtered.selected_paths(), filtered.paths);
        app.handle(Event::Key(hide, window::Key::Escape)).unwrap();
        let scene = window::scene(hide).unwrap();

        let mut grid = (*scene).clone();
        grid.style.item_view = ItemView::Grid;
        grid.style.grid_columns = Some(1);
        grid.show_names = true;
        let grid_bounds = Bounds { height: px(230, grid.dpi), ..bounds };
        let second_row = (grid.viewport(grid_bounds).y..grid_bounds.bottom())
            .find(|&y| matches!(grid.hit(grid_bounds, x, y), Hit::Item(1)))
            .expect("the second grid row fits in the test viewport");
        let two_line_height = grid.fit_height(grid_bounds.width);
        let two_line_scroll = grid.max_scroll(grid_bounds);
        grid.style.grid_label_lines = rustyfences::layout::GridLabelLines::Three;
        assert!(grid.fit_height(grid_bounds.width) > two_line_height);
        assert!(grid.max_scroll(grid_bounds) > two_line_scroll);
        assert!(matches!(grid.hit(grid_bounds, x, second_row), Hit::Item(0)));
        let band = Bounds { x, y: second_row, width: 1, height: 1 };
        assert_eq!(grid.band_paths(grid_bounds, band).collect::<Vec<_>>(), grid.paths[..1]);

        app.handle(Event::Wheel(hide, -15)).unwrap();
        assert_eq!(scene.scroll.get().offset, 0);
        assert!(app.tick_panels(now + Duration::from_millis(16), 0.016, point, hide, false));
        assert!(scene.scroll.get().offset > 0);
        app.handle(Event::Wheel(hide, -120)).unwrap();
        app.tick_panels(now + Duration::from_millis(160), 0.144, point, hide, false);
        assert!(matches!(scene.hit(bounds, x, y), Hit::Item(i) if i > 0));
        // SAFETY: The private desktop's test fence owns this paint DC and WM_PAINT takes no data.
        unsafe { SendMessageW(hide, WM_PAINT, None, None); }
        assert_eq!(glass::frame_scroll(hide).offset, scene.scroll.get().offset);

        let bar = scene.scrollbar(bounds).unwrap();
        app.press(hide, POINT { x: bar.track.x + 3, y: bar.thumb.y + 2 });
        app.drag_scrollbar(hide, bar.track.bottom());
        assert_eq!(scene.scroll.get().offset, bar.limit);
        app.handle(Event::Cancel(hide)).unwrap();
        app.tick_panels(now + Duration::from_millis(180), 0.02, point, HWND::default(), false);
        assert!(!scene.scroll.get().visible);

        let hidden_id = app.panels[app.index(hide).unwrap()].id.clone();
        let old_height = app.layout.zone(&hidden_id).unwrap().bounds.height;
        app.layout.zone_mut(&hidden_id).unwrap().style.auto_height = true;
        app.draw(app.index(hide).unwrap());
        assert_eq!(app.layout.zone(&hidden_id).unwrap().bounds.height, old_height);
        assert!(app.panels[app.index(hide).unwrap()].full.height >= old_height);
        app.layout.zone_mut(&hidden_id).unwrap().style.auto_height = false;
        app.draw(app.index(hide).unwrap());
        assert_eq!(app.panels[app.index(hide).unwrap()].full.height, old_height);

        app.new_fence(POINT { x: 90, y: 120 }, None, None, true).unwrap();
        let empty = app.panels.last().unwrap().hwnd;
        let empty_id = app.panels.last().unwrap().id.clone();
        app.layout.zone_mut(&empty_id).unwrap().style.hide_empty = true;
        app.sync_visibility();
        // SAFETY: Both visibility checks use the live empty fence on the private desktop.
        assert!(!unsafe { IsWindowVisible(empty) }.as_bool());
        app.action(ctrl, Action::ToggleEmptyFences).unwrap();
        assert!(unsafe { IsWindowVisible(empty) }.as_bool());
        app.action(ctrl, Action::ToggleEmptyFences).unwrap();
        app.handle(Event::Drop(empty, None, vec![source.clone()])).unwrap();
        // SAFETY: Adding a reference should reveal this same private test window.
        assert!(unsafe { IsWindowVisible(empty) }.as_bool());

        let renamed = source.with_file_name("renamed.txt");
        fs::write(&renamed, "existing file").unwrap();
        assert!(app.commit_file_rename(&source, "renamed.txt").is_err());
        assert_eq!(fs::read_to_string(&renamed).unwrap(), "existing file");
        fs::remove_file(&renamed).unwrap();
        app.commit_file_rename(&source, "renamed.txt").unwrap();
        assert!(!source.exists());
        assert!(matches!(&app.layout.zone(&empty_id).unwrap().content,
            ZoneContent::Group { items } if items == std::slice::from_ref(&renamed)));
        app.undo().unwrap();
        assert!(source.is_file() && !renamed.exists());
        app.redo().unwrap();
        assert!(renamed.is_file() && !source.exists());
        app.undo().unwrap();
        assert!(source.is_file() && !renamed.exists());
        drop(scene);

        let shortcut = directory.join("Shortcut.URL");
        let renamed_shortcut = directory.join("New shortcut.URL");
        fs::write(&shortcut, "[InternetShortcut]\r\nURL=https://example.com/\r\n").unwrap();
        app.commit_file_rename(&shortcut, "New shortcut").unwrap();
        assert!(renamed_shortcut.is_file() && !shortcut.exists());
        app.undo().unwrap();
        assert!(shortcut.is_file() && !renamed_shortcut.exists());
        fs::remove_file(shortcut).unwrap();

        let group = app.panels.iter().find(|panel| panel.id == empty_id).unwrap().hwnd;
        let windows = app.panels.len();
        app.open_folder_tab(group, nested.clone()).unwrap();
        assert_eq!(app.panels.len(), windows);
        let stack = app.layout.stack(&empty_id).unwrap();
        assert!(matches!(&app.layout.zone(&stack.active).unwrap().content,
            ZoneContent::Folder { path } if path == &nested));
        let portal = stack.active.clone();
        let group = app.panels.iter().find(|panel| panel.id == empty_id).unwrap().hwnd;
        let scene = window::scene(group).unwrap();
        assert_eq!(scene.tabs[scene.active].drop_mode, None);
        app.action(group, Action::PortalCopyDrop).unwrap();
        let scene = window::scene(group).unwrap();
        assert_eq!(scene.tabs[scene.active].drop_mode, Some(DropMode::Portal {
            folder: nested.clone(), allow_move: false,
        }));
        let existing = nested.join(source.file_name().unwrap());
        fs::write(&existing, "keep this file").unwrap();
        let before: HashSet<_> = fs::read_dir(&nested).unwrap()
            .map(|entry| entry.unwrap().path()).collect();
        app.handle(Event::PortalDrop {
            id: portal.clone(), folder: nested.clone(), items: vec![source.clone()],
            operation: file_operations::Operation::Copy,
        }).unwrap();
        let outcome = app.portal_rx.recv_timeout(Duration::from_secs(8)).unwrap();
        assert_eq!(outcome.folder, nested);
        outcome.result.unwrap();
        assert_eq!(fs::read_to_string(&existing).unwrap(), "keep this file");
        assert_eq!(fs::read_to_string(&source).unwrap(), "a file in the test profile");
        let copied = fs::read_dir(&nested).unwrap().map(|entry| entry.unwrap().path())
            .find(|path| !before.contains(path)).unwrap();
        assert_eq!(fs::read_to_string(&copied).unwrap(), fs::read_to_string(&source).unwrap());
        fs::remove_file(existing).unwrap();
        fs::remove_file(copied).unwrap();
        let moving = source.with_file_name("move fixture.txt");
        fs::write(&moving, "move source").unwrap();
        let conflict = nested.join(moving.file_name().unwrap());
        fs::write(&conflict, "preserve destination").unwrap();
        app.action(group, Action::PortalMoveDrop).unwrap();
        app.handle(Event::PortalDrop {
            id: portal.clone(), folder: nested.clone(), items: vec![moving.clone()],
            operation: file_operations::Operation::Move,
        }).unwrap();
        app.portal_rx.recv_timeout(Duration::from_secs(8)).unwrap().result.unwrap();
        assert!(!moving.exists());
        assert_eq!(fs::read_to_string(&conflict).unwrap(), "preserve destination");
        let moved = fs::read_dir(&nested).unwrap().filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| fs::read_to_string(path).as_deref().is_ok_and(|text| text == "move source"))
            .expect("Windows should move the source under an unoccupied name");
        fs::remove_file(moved).unwrap();
        app.action(group, Action::PortalRecycle).unwrap();
        app.action(group, Action::RecycleItems(vec![source.clone(), conflict.clone()])).unwrap();
        match app.portal_rx.recv_timeout(Duration::from_secs(8)).unwrap().result {
            Ok(()) => assert!(!conflict.exists()),
            Err(error) => {
                eprintln!("Windows could not recycle the fixture: {error}");
                assert_eq!(fs::read_to_string(&conflict).unwrap(), "preserve destination");
                fs::remove_file(conflict).unwrap();
            }
        }
        assert!(source.is_file(), "a portal must never recycle items from outside its folder");
        app.undo().unwrap();
        app.undo().unwrap();
        app.undo().unwrap();
        app.undo().unwrap();
        assert!(app.layout.stack(&empty_id).is_none());

        let group = app.panels.iter().find(|panel| panel.id == empty_id).unwrap().hwnd;
        app.new_fence(POINT { x: 90, y: 120 }, None, None, true).unwrap();
        let companion = app.panels.last().unwrap().hwnd;
        let companion_id = app.panels.last().unwrap().id.clone();
        let title = POINT { x: 24, y: 12 };
        let ctrl_click = Modifiers { ctrl: true, shift: false };
        app.press_with_modifiers(group, title, ctrl_click);
        app.press_with_modifiers(companion, title, ctrl_click);
        assert_eq!(app.selected_fences.len(), 2);
        let original = app.layout.zone(&empty_id).unwrap().bounds;
        let other = app.layout.zone(&companion_id).unwrap().bounds;
        app.press(group, title);
        let start = POINT { x: original.x + title.x, y: original.y + title.y };
        let drag = app.drag.as_mut().unwrap();
        assert_eq!(drag.companions.len(), 1);
        drag.start = start;
        let end = POINT { x: start.x + 23, y: start.y + 21 };
        app.drag_to(end);
        assert_eq!(app.panels[app.index(group).unwrap()].full.x, original.x + 23);
        assert_eq!(app.panels[app.index(companion).unwrap()].full.y, other.y + 21);
        assert_eq!(app.layout.zone(&empty_id).unwrap().bounds, original);
        app.finish_drag(end, true).unwrap();
        assert_eq!(app.layout.zone(&empty_id).unwrap().bounds.x, original.x + 23);
        assert_eq!(app.layout.zone(&companion_id).unwrap().bounds.y, other.y + 21);
        app.undo().unwrap();
        assert_eq!(app.layout.zone(&empty_id).unwrap().bounds, original);
        assert_eq!(app.layout.zone(&companion_id).unwrap().bounds, other);

        let group = app.panels.iter().find(|panel| panel.id == empty_id).unwrap().hwnd;
        let companion = app.panels.iter().find(|panel| panel.id == companion_id).unwrap().hwnd;
        let blocker = app.panels.iter().position(|panel| {
            panel.hwnd != group && panel.hwnd != companion && app.is_visible(&panel.id)
        }).expect("a visible fence outside the selection");
        let blocker_bounds = app.panels[blocker].shown;
        app.panels[blocker].shown = Bounds { x: original.x + 23, y: original.y + 21, ..original };
        let appearance = app.layout.appearance.clone();
        app.layout.appearance.get_or_insert_with(Appearance::default).snapping.allow_overlap = false;
        app.move_fence_selection(&[(group, original), (companion, other)], 23, 21, end);
        assert_eq!(app.panels[app.index(group).unwrap()].full, original);
        assert_eq!(app.panels[app.index(companion).unwrap()].full, other);
        app.layout.appearance = appearance;
        app.panels[blocker].shown = blocker_bounds;

        let publication = directory.join("desktop-icons.json");
        let hidden_file = directory.join("private-fixture.txt");
        fs::write(&hidden_file, "fixture").unwrap();
        let hidden_name = system::wide(&hidden_file);
        // SAFETY: This changes only the attribute of the isolated fixture created above.
        unsafe {
            windows::Win32::Storage::FileSystem::SetFileAttributesW(
                PCWSTR(hidden_name.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN,
            ).unwrap();
        }
        let owner = app.panels.iter().find(|panel| panel.id == empty_id).unwrap().hwnd;
        app.handle(Event::Drop(owner, None, vec![hidden_file.clone()])).unwrap();
        wait_for_items(&mut app, owner, 1);
        assert_eq!(window::scene(owner).unwrap().paths, vec![source.clone()]);
        let mut appearance = app.layout.appearance();
        appearance.interaction.show_hidden_files = true;
        app.apply_appearance(appearance.clone()).unwrap();
        wait_for_items(&mut app, owner, 2);
        assert!(window::scene(owner).unwrap().hidden_files.contains(&hidden_file));
        appearance.interaction.show_hidden_files = false;
        app.apply_appearance(appearance).unwrap();
        wait_for_items(&mut app, owner, 1);
        app.desktop_icons = desktop_icons::DesktopIcons::new(Some(publication.clone()), ctrl);
        app.interaction.hide_grouped_desktop_icons = true;
        app.refresh_desktop_icons();
        let payload: serde_json::Value = serde_json::from_slice(&fs::read(&publication).unwrap()).unwrap();
        assert_eq!(payload["controller"], ctrl.0 as usize);
        assert!(payload["paths"].as_array().unwrap().iter().any(|path| path.as_str().unwrap() == source.to_string_lossy()));
        // SAFETY: The call only reads the isolated test controller's publication marker.
        let property = || unsafe { GetPropW(ctrl, w!("rustyfiles.RustyFencesDesktopIcons")) };
        assert_eq!(property().0, ctrl.0);
        let mut appearance = app.layout.appearance();
        appearance.interaction.hide_grouped_desktop_icons = false;
        app.apply_appearance(appearance).unwrap();
        assert!(property().is_invalid());
        fs::remove_file(publication).unwrap();
        fs::remove_file(hidden_file).unwrap();

        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN.0;
        app.desktop_files = desktop_files::DesktopFiles::for_test(
            directory.clone(),
            directory.join("desktop-file-visibility.json"),
        );
        let mut appearance = app.layout.appearance();
        appearance.interaction.hide_grouped_desktop_files = true;
        app.apply_appearance(appearance).unwrap();
        assert_ne!(fs::metadata(&source).unwrap().file_attributes() & HIDDEN, 0);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            app.tick().unwrap();
            let scanned = app.folders.values().any(|folder| {
                folder.entries.iter().any(|entry| entry.path == source && entry.hidden)
            });
            if scanned {
                break;
            }
            assert!(Instant::now() < deadline, "the group did not observe its file's Hidden attribute");
            std::thread::sleep(Duration::from_millis(8));
        }
        let scene = window::scene(owner).unwrap();
        assert!(scene.paths.contains(&source));
        assert!(!scene.hidden_files.contains(&source));

        drop_on_collapsed_group(&mut app, &nested);
        drop(app);
        assert_eq!(fs::metadata(&source).unwrap().file_attributes() & HIDDEN, 0);
        window::destroy(cover, false);
        fs::remove_file(file).unwrap();
        fs::remove_file(source).unwrap();
        fs::remove_file(preview).unwrap();
        fs::remove_dir(nested).unwrap();
        fs::remove_file(directory.join("desktop-file-visibility.lock")).unwrap();
        fs::remove_dir(directory).unwrap();
        interface::test_cascade();
    })
    .join();
    // SAFETY: The thread has exited and closed its windows, and this handle is owned by the test.
    unsafe {
        CloseDesktop(desktop).unwrap();
    }
    result.unwrap();
}
