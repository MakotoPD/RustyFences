use super::system::{Look, color, wide};
use windows::Win32::Foundation::{RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::core::PCWSTR;

pub struct Font(HFONT);

impl Font {
    pub fn new(look: &Look, size: u32, dpi: u32, bold: bool) -> Self {
        let face = wide(&look.font);
        // SAFETY: CreateFontW copies the terminated name. This Font owns the returned handle.
        Self(unsafe {
            CreateFontW(
                -(look.text_px(size, dpi) as i32),
                0,
                0,
                0,
                if bold { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0.into(),
                PCWSTR(face.as_ptr()),
            )
        })
    }

    pub fn raw(&self) -> HFONT {
        self.0
    }

    pub fn measure(&self, dc: HDC, label: &[u16]) -> u32 {
        let mut size = SIZE::default();
        // SAFETY: The DC is in use on this thread. The font and label live through measurement,
        // and the selected font is restored before returning.
        unsafe {
            let previous = SelectObject(dc, self.0.into());
            let _ = GetTextExtentPoint32W(dc, label, &mut size);
            SelectObject(dc, previous);
        }
        size.cx.max(0) as u32
    }

    pub fn draw(
        &self,
        dc: HDC,
        mut area: RECT,
        label: &str,
        ink: [u8; 3],
        align: DRAW_TEXT_FORMAT,
    ) {
        let mut content: Vec<_> = label.encode_utf16().collect();
        // SAFETY: This draw uses a live DC, a writable RECT and a length-bounded string. Restore
        // the font and text state before handing the borrowed DC back to the caller.
        unsafe {
            let previous_font = SelectObject(dc, self.0.into());
            let previous_mode = SetBkMode(dc, TRANSPARENT);
            let previous_ink = SetTextColor(dc, color(ink));
            DrawTextW(
                dc,
                &mut content,
                &mut area,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
            );
            SetTextColor(dc, previous_ink);
            SetBkMode(dc, BACKGROUND_MODE(previous_mode as u32));
            SelectObject(dc, previous_font);
        }
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: Selection is restored by callers, or the controls using it have been destroyed.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

pub fn box_fill(dc: HDC, rect: RECT, rgb: [u8; 3]) {
    // SAFETY: The brush is valid for this paint call and is released on return.
    unsafe {
        let brush = CreateSolidBrush(color(rgb));
        if !brush.is_invalid() {
            FillRect(dc, &rect, brush);
            let _ = DeleteObject(brush.into());
        }
    }
}

pub fn rounded(dc: HDC, rect: RECT, radius: i32, fill: [u8; 3], border: [u8; 3]) {
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    // SAFETY: The temporary pen and brush are selected only into the caller's live DC. Previous
    // objects are restored before the new ones are deleted.
    unsafe {
        let brush = CreateSolidBrush(color(fill));
        let pen = CreatePen(PS_SOLID, 1, color(border));
        if !brush.is_invalid() && !pen.is_invalid() {
            let old_brush = SelectObject(dc, brush.into());
            let old_pen = SelectObject(dc, pen.into());
            let _ = RoundRect(
                dc,
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                radius * 2,
                radius * 2,
            );
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
        }
        let _ = DeleteObject(pen.into());
        let _ = DeleteObject(brush.into());
    }
}
