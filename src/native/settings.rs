use super::system::wide;
use rustyfences::layout::{Appearance, Material};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, TBM_SETPOS, TBM_SETRANGE,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const DIALOG: usize = 101;
const MATERIAL: i32 = 110;
const OPACITY: i32 = 111;
const PERCENT: i32 = 112;
const TBM_GETPOS: u32 = WM_USER;
const USER_DATA: WINDOW_LONG_PTR_INDEX =
    WINDOW_LONG_PTR_INDEX((size_of::<isize>() + size_of::<DLGPROC>()) as i32);

const MATERIALS: [(Material, &str); 6] = [
    (Material::Host, "Follow RustyFiles"),
    (Material::LiquidGlass, "Liquid Glass"),
    (Material::Blur, "Acrylic blur"),
    (Material::Glass, "Mica"),
    (Material::MicaAlt, "Mica Alt"),
    (Material::Solid, "Solid"),
];

pub fn open(owner: HWND, mut appearance: Appearance) -> Result<Option<Appearance>, String> {
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES,
    };
    // SAFETY: The control descriptor and appearance stay alive during this synchronous dialog.
    // DIALOG is a MAKEINTRESOURCEW identifier for a dialog compiled into this executable.
    unsafe {
        if !InitCommonControlsEx(&controls).as_bool() {
            return Err("The Windows opacity slider could not be initialized.".into());
        }
        let module = GetModuleHandleW(None).map_err(|error| error.to_string())?;
        let result = DialogBoxParamW(
            Some(module.into()),
            PCWSTR(DIALOG as *const u16),
            Some(owner),
            Some(dialog_proc),
            LPARAM((&raw mut appearance) as isize),
        );
        match result {
            -1 => Err(windows::core::Error::from_thread().to_string()),
            1 => Ok(Some(appearance)),
            _ => Ok(None),
        }
    }
}

fn update_percent(dialog: HWND) -> u8 {
    // SAFETY: The dialog owns the native slider and status label. SetDlgItemTextW copies its text.
    unsafe {
        let opacity = SendDlgItemMessageW(dialog, OPACITY, TBM_GETPOS, WPARAM(0), LPARAM(0))
            .0
            .clamp(0, 100) as u8;
        let label = wide(format!("{opacity}%"));
        let _ = SetDlgItemTextW(dialog, PERCENT, PCWSTR(label.as_ptr()));
        opacity
    }
}

unsafe extern "system" fn dialog_proc(dialog: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> isize {
    // SAFETY: WM_INITDIALOG receives the caller-owned Appearance pointer. Its lifetime spans the
    // modal dialog. All control messages target controls within this dialog.
    unsafe {
        match message {
            WM_INITDIALOG => {
                SetWindowLongPtrW(dialog, USER_DATA, lp.0);
                let appearance = &*(lp.0 as *const Appearance);
                for (_, title) in MATERIALS {
                    let title = wide(title);
                    SendDlgItemMessageW(
                        dialog,
                        MATERIAL,
                        CB_ADDSTRING,
                        WPARAM(0),
                        LPARAM(title.as_ptr() as isize),
                    );
                }
                let choice = MATERIALS
                    .iter()
                    .position(|(material, _)| *material == appearance.material)
                    .unwrap_or_default();
                SendDlgItemMessageW(dialog, MATERIAL, CB_SETCURSEL, WPARAM(choice), LPARAM(0));
                SendDlgItemMessageW(dialog, OPACITY, TBM_SETRANGE, WPARAM(1), LPARAM(100 << 16));
                SendDlgItemMessageW(
                    dialog,
                    OPACITY,
                    TBM_SETPOS,
                    WPARAM(1),
                    LPARAM(appearance.title_opacity.into()),
                );
                update_percent(dialog);
                1
            }
            WM_HSCROLL => {
                update_percent(dialog);
                1
            }
            WM_COMMAND if i32::from(wp.0 as u16) == IDOK.0 => {
                let appearance = &mut *(GetWindowLongPtrW(dialog, USER_DATA) as *mut Appearance);
                let selected =
                    SendDlgItemMessageW(dialog, MATERIAL, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                if let Some((material, _)) = MATERIALS.get(selected as usize) {
                    appearance.material = *material;
                }
                appearance.title_opacity = update_percent(dialog);
                let _ = EndDialog(dialog, 1);
                1
            }
            WM_CLOSE | WM_COMMAND
                if message == WM_CLOSE || i32::from(wp.0 as u16) == IDCANCEL.0 =>
            {
                let _ = EndDialog(dialog, 0);
                1
            }
            _ => 0,
        }
    }
}
