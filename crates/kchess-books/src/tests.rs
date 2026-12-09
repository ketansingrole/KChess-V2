use super::*;

fn pdf(pages: &[(u32, u32, &str)]) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            (0..pages.len())
                .map(|k| format!("{} 0 R", 3 + 2 * k))
                .collect::<Vec<_>>()
                .join(" "),
            pages.len()
        ),
    ];
    for (k, (width, height, content)) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Contents {} 0 R >>",
            4 + 2 * k
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (k, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{object}\nendobj\n", k + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

#[test]
fn what_is_no_book_is_refused() {
    assert_eq!(
        Book::open(b"PK\x03\x04 a zip".to_vec()).unwrap_err(),
        Refusal::Unreadable
    );
    assert_eq!(Book::open(Vec::new()).unwrap_err(), Refusal::Unreadable);
    assert_eq!(Book::open(pdf(&[])).unwrap_err(), Refusal::Empty);
    assert_eq!(
        Refusal::Locked.to_string(),
        "That PDF is locked with a password"
    );
}

