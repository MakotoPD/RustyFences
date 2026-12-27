use super::*;
use std::fs;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW,
    DESKTOP_ENUMERATE, DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, SetThreadDesktop,
};
use windows::Win32::UI::Controls::TBM_SETPOS;

unsafe extern "system" fn change_opacity(owner: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: This timer runs inside our test desktop's modal loop. Its only matching dialog
    // and child trackbar belong to this thread. All messages carry integers or window handles.
    unsafe {
        let Ok(dialog) = FindWindowW(w!("#32770"), w!("RustyFences Settings")) else {
            return;
        };
        let _ = KillTimer(Some(owner), timer);
        if let Ok(slider) = GetDlgItem(Some(dialog), 116) {
            SendMessageW(slider, TBM_SETPOS, Some(WPARAM(1)), Some(LPARAM(31)));
            SendMessageW(
                dialog,
                WM_HSCROLL,
                Some(WPARAM(0)),
                Some(LPARAM(slider.0 as isize)),
            );
        }
        let _ = PostMessageW(Some(dialog), WM_COMMAND, WPARAM(IDOK.0 as usize), LPARAM(0));
    }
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
        let directory = std::env::temp_dir().join(&name);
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
        let source = directory.join("test-file.txt");
        fs::write(&source, "a file in the test profile").unwrap();
        app.handle(Event::Drop(first, vec![source.clone(), source.clone()]))
            .unwrap();
        assert!(matches!(&app.layout.zones[0].content, ZoneContent::Group { items } if items == std::slice::from_ref(&source)));
        // SAFETY: Both windows are owned by this test thread. Query and change only their z-order.
        unsafe {
            assert_eq!(GetWindow(first, GW_HWNDNEXT).unwrap(), cover);
            let _ = ShowWindow(first, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(first).as_bool());
        }
        app.anchor();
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

        let appearance = Appearance { material: Material::Solid, title_opacity: 25, ..Appearance::default() };
        // SAFETY: The timer is scoped to the test-owned controller on the private desktop.
        unsafe {
            assert_ne!(SetTimer(Some(ctrl), 42, 16, Some(change_opacity)), 0);
        }
        let selected = settings::open(ctrl, appearance, &app.host_look, false).unwrap().unwrap();
        assert_eq!(selected.title_opacity, 31);
        app.apply_appearance(selected.clone()).unwrap();
        let now = Instant::now();
        app.tick_panels(now, 0.016, POINT::default(), HWND::default(), false);
        for panel in &app.panels {
            assert_eq!(window::scene(panel.hwnd).unwrap().title_opacity, 31);
            assert_eq!(panel.material.map(|(material, _)| material), Some(Material::Solid));
        }
        assert_eq!(system::load(&file).unwrap().appearance(), selected);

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
        app.tick_panels(now, 0.2, p, second, false);
        assert_eq!(app.panels[1].shown, expanded);
        assert_eq!(view::client(second).height, expanded.height);
        app.tick_panels(now, 0.2, p, HWND::default(), false);
        app.tick_panels(
            now + Duration::from_millis(250),
            0.2,
            p,
            HWND::default(),
            false,
        );
        assert_eq!(app.panels[1].shown, collapsed);

        let target = app.panels[1].id.clone();
        app.action(first, Action::Merge(target.clone())).unwrap();
        assert_eq!(app.panels.len(), 1);
        app.action(second, Action::Icon(Icon::Star)).unwrap();
        let saved = system::load(&file).unwrap();
        assert_eq!(saved.stacks.len(), 1);
        let active = &saved.stacks[0].active;
        assert_eq!(saved.zone(active).unwrap().style.icon, Icon::Star);
        assert_eq!(fs::read_to_string(&source).unwrap(), "a file in the test profile");
        let drop_at = POINT { x: expanded.right() + 70, y: expanded.bottom() + 70 };
        app.drag = Some(Drag {
            hwnd: second,
            start: p,
            base: expanded,
            resize: false,
            tab: Some(target.clone()),
            moved: true,
        });
        app.finish_drag(drop_at, true).unwrap();
        assert!(system::load(&file).unwrap().stacks.is_empty());
        assert_eq!(app.panels.len(), 2);
        assert_eq!(app.layout.zone(&target).unwrap().dock, None);
        assert_eq!(app.layout.zone(active).unwrap().bounds, expanded);
        drop(app);
        window::destroy(cover, false);
        fs::remove_file(file).unwrap();
        fs::remove_file(source).unwrap();
        fs::remove_dir(directory).unwrap();
    })
    .join();
    // SAFETY: The thread has exited and closed its windows, and this handle is owned by the test.
    unsafe {
        CloseDesktop(desktop).unwrap();
    }
    result.unwrap();
}
