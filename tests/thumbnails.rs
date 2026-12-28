#![cfg(windows)]

use std::fmt::Write as _;
use std::fs;
use std::process::Command;

#[test]
fn pdf_thumbnail_contains_the_first_page() {
    let path = std::env::temp_dir().join(format!("rustyfences-pages-{}.pdf", std::process::id()));
    fs::write(&path, two_pages()).unwrap();
    let rendered = Command::new(env!("CARGO_BIN_EXE_rustyfences"))
        .arg("--pdf-thumbnail")
        .arg(&path)
        .arg("56")
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    assert!(
        rendered.status.success(),
        "PDF helper exited with {}",
        rendered.status
    );
    let (header, pixels) = rendered.stdout.split_at(8);
    let width = u32::from_le_bytes(header[..4].try_into().unwrap());
    let height = u32::from_le_bytes(header[4..].try_into().unwrap());
    assert!(width < height && height <= 56);
    assert_eq!(pixels.len(), (width * height * 4) as usize);
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[2] > 200 && p[0] < 30 && p[1] < 30)
    );
    assert!(
        !pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > 200 && p[2] < 30)
    );
}

fn two_pages() -> String {
    let page = |color: &str| {
        let body = format!("{color} rg\n0 0 100 200 re f\n");
        format!("<< /Length {} >>\nstream\n{body}endstream", body.len())
    };
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 200] /Contents 4 0 R >>".to_owned(),
        page("1 0 0"),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 200] /Contents 6 0 R >>".to_owned(),
        page("0 0 1"),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut positions = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        positions.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
    }
    let start = pdf.len();
    writeln!(pdf, "xref\n0 7\n0000000000 65535 f ").unwrap();
    for position in positions {
        writeln!(pdf, "{position:010} 00000 n ").unwrap();
    }
    write!(
        pdf,
        "trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    )
    .unwrap();
    pdf
}
