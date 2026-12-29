use super::*;
use std::io::Write;
use std::path::PathBuf;

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("blackcat-doc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A zip file with the given parts (stored, no compression).
fn zip_with(path: &Path, parts: &[(&str, &str)]) {
    let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in parts {
        w.start_file(*name, opts).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

/// A one-page PDF saying `text`, with a correct cross-reference table.
fn pdf_with(path: &Path, text: &str) {
    let stream = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
    for off in offsets {
        out.push_str(&format!("{off:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1));
    std::fs::write(path, out).unwrap();
}

#[test]
fn kinds_come_from_the_extension() {
    assert_eq!(kind(Path::new("a/B.PDF")), Some(Doc::Pdf));
    assert_eq!(kind(Path::new("r.docx")), Some(Doc::Word));
    assert_eq!(kind(Path::new("t.xlsx")), Some(Doc::Sheet));
    assert_eq!(kind(Path::new("t.xls")), Some(Doc::Sheet));
    assert_eq!(kind(Path::new("s.pptx")), Some(Doc::Slides));
    assert_eq!(kind(Path::new("notes.md")), None);
    assert_eq!(kind(Path::new("old.doc")), None);
}

#[test]
fn xml_text_keeps_runs_paragraphs_tabs_and_entities() {
    let xml = r#"<w:body><w:p><w:r><w:t>ລົດ</w:t></w:r><w:r><w:t xml:space="preserve"> Vios &amp; Yaris</w:t></w:r></w:p>
        <w:tbl><w:p><w:r><w:t>A</w:t><w:tab/><w:t>&#3742;&#x0E9A;</w:t><w:br/><w:t>2</w:t></w:r></w:p></w:tbl></w:body>"#;
    assert_eq!(xml_text(xml, "w"), "ລົດ Vios & Yaris\nA\tພບ\n2");
}

#[test]
fn a_stray_ampersand_is_kept() {
    assert_eq!(unescape("R&D &unknown; &lt;"), "R&D &unknown; <");
}

#[test]
fn word_and_powerpoint_text_comes_out() {
    let d = temp("office");
    let docx = d.join("a.docx");
    zip_with(&docx, &[("word/document.xml", "<w:document><w:body><w:p><w:r><w:t>ສະບາຍດີ Word</w:t></w:r></w:p></w:body></w:document>")]);
    assert_eq!(extract(&docx, Doc::Word).unwrap(), "ສະບາຍດີ Word");

    let pptx = d.join("s.pptx");
    let slide = |t: &str| format!("<p:sld><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>");
    let (one, two, ten) = (slide("first"), slide("second"), slide("tenth"));
    zip_with(&pptx, &[("ppt/slides/slide10.xml", &ten), ("ppt/slides/slide2.xml", &two), ("ppt/slides/slide1.xml", &one)]);
    let t = extract(&pptx, Doc::Slides).unwrap();
    assert_eq!(t, "--- Slide 1 ---\nfirst\n\n--- Slide 2 ---\nsecond\n\n--- Slide 10 ---\ntenth");
}

#[test]
fn excel_sheets_become_tab_separated_rows() {
    let d = temp("xlsx");
    let x = d.join("t.xlsx");
    zip_with(
        &x,
        &[
            ("[Content_Types].xml", r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#),
            ("_rels/.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
            ("xl/workbook.xml", r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="ລາຄາ" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
            ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
            ("xl/worksheets/sheet1.xml", r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Car</t></is></c><c r="B1" t="inlineStr"><is><t>Price</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Vios</t></is></c><c r="B2"><v>21000</v></c></row></sheetData></worksheet>"#),
        ],
    );
    assert_eq!(extract(&x, Doc::Sheet).unwrap(), "--- Sheet: ລາຄາ ---\nCar\tPrice\nVios\t21000");
}

#[test]
fn pdf_text_comes_out() {
    let d = temp("pdf");
    let p = d.join("a.pdf");
    pdf_with(&p, "Hello from a PDF");
    assert!(extract(&p, Doc::Pdf).unwrap().contains("Hello from a PDF"));
}

#[test]
fn broken_and_empty_documents_say_why() {
    let d = temp("bad");
    let p = d.join("x.pdf");
    std::fs::write(&p, "not a pdf at all").unwrap();
    assert!(extract(&p, Doc::Pdf).unwrap_err().contains("could not read this PDF"));
    let w = d.join("x.docx");
    std::fs::write(&w, "not a zip").unwrap();
    assert!(extract(&w, Doc::Word).unwrap_err().contains("not a valid Office file"));
    let e = d.join("e.docx");
    zip_with(&e, &[("word/document.xml", "<w:document><w:body/></w:document>")]);
    assert!(extract(&e, Doc::Word).unwrap_err().contains("no text"));
    assert!(extract(&d.join("missing.pdf"), Doc::Pdf).unwrap_err().contains("not found"));
}

/// A real document on this computer (prints the start of its text):
/// $env:DOC="C:\path\file.pdf"; cargo test --lib real_document -- --ignored --nocapture
#[test]
#[ignore]
fn real_document() {
    let p = PathBuf::from(std::env::var("DOC").expect("DOC=path"));
    let started = std::time::Instant::now();
    let text = extract(&p, kind(&p).expect("a document")).unwrap();
    println!("{} chars in {:?}\n---\n{}", text.chars().count(), started.elapsed(), text.chars().take(400).collect::<String>());
}
