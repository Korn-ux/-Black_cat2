//! Text out of office documents: PDF, Word (.docx), Excel (.xlsx, .xls,
//! .ods) and PowerPoint (.pptx). Used by read_file and by files the user
//! attaches in the chat. Only the words come out (no layout, no pictures);
//! a scanned PDF has none.

use std::io::Read;
use std::path::Path;

/// Biggest document opened (they are mostly pictures and zip overhead).
pub const DOC_MAX_BYTES: u64 = 30 * 1024 * 1024;
/// Rows read per sheet, so a huge export doesn't stall the app.
const SHEET_ROWS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Doc {
    Pdf,
    Word,
    Sheet,
    Slides,
}

/// Which kind of document a file name is, if any.
pub fn kind(p: &Path) -> Option<Doc> {
    let ext = p.extension()?.to_string_lossy().to_lowercase();
    Some(match ext.as_str() {
        "pdf" => Doc::Pdf,
        "docx" => Doc::Word,
        "xlsx" | "xlsm" | "xls" | "ods" => Doc::Sheet,
        "pptx" => Doc::Slides,
        _ => return None,
    })
}

/// The document's text. Errors are short English notes for the model.
pub fn extract(p: &Path, doc: Doc) -> Result<String, String> {
    let size = std::fs::metadata(p).map_err(|_| format!("not found: {}", p.display()))?.len();
    if size > DOC_MAX_BYTES {
        return Err(format!("too big to read ({} MB; max 30 MB)", size / 1_048_576));
    }
    let text = match doc {
        Doc::Pdf => pdf(p)?,
        Doc::Word => office_xml(p, &["word/document.xml"], "w")?,
        Doc::Slides => slides(p)?,
        Doc::Sheet => sheets(p)?,
    };
    if text.trim().is_empty() {
        return Err(match doc {
            Doc::Pdf => "this PDF has no text to read (it is probably scanned pictures)".into(),
            _ => "this document has no text in it".into(),
        });
    }
    Ok(text)
}

fn pdf(p: &Path) -> Result<String, String> {
    let bytes = std::fs::read(p).map_err(|e| format!("could not read: {e}"))?;
    // The PDF parser can panic on broken files: keep that from taking the app down.
    let out = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes));
    match out {
        Ok(Ok(t)) => Ok(tidy_pdf(&t)),
        Ok(Err(e)) => Err(format!("could not read this PDF ({e}); it may be locked with a password")),
        Err(_) => Err("could not read this PDF (the file looks damaged)".into()),
    }
}

/// PDF text comes with runs of blank lines between pages and blocks.
fn tidy_pdf(t: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in t.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(line);
    }
    out
}

fn open_zip(p: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let f = std::fs::File::open(p).map_err(|e| format!("could not read: {e}"))?;
    zip::ZipArchive::new(f).map_err(|_| "could not open this document (not a valid Office file)".to_string())
}

fn zip_text(z: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Result<String, String> {
    let mut entry = z.by_name(name).map_err(|_| format!("part missing in the document: {name}"))?;
    let mut s = String::new();
    // Guard against zip bombs: no part over 50 MB of XML.
    entry.by_ref().take(50 * 1024 * 1024).read_to_string(&mut s).map_err(|e| format!("could not read: {e}"))?;
    Ok(s)
}

/// Text of some XML parts of a .docx/.pptx (`ns` is the tag prefix: w or a).
fn office_xml(p: &Path, parts: &[&str], ns: &str) -> Result<String, String> {
    let mut z = open_zip(p)?;
    let mut out = Vec::new();
    for part in parts {
        out.push(xml_text(&zip_text(&mut z, part)?, ns));
    }
    Ok(out.join("\n\n"))
}

/// Slides in order (slide2 before slide10), each under its number.
fn slides(p: &Path) -> Result<String, String> {
    let mut z = open_zip(p)?;
    let mut nums: Vec<u32> = z
        .file_names()
        .filter_map(|n| n.ok())
        .filter_map(|n| n.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok())
        .collect();
    nums.sort_unstable();
    let mut out = String::new();
    for n in nums {
        let text = xml_text(&zip_text(&mut z, &format!("ppt/slides/slide{n}.xml"))?, "a");
        out.push_str(&format!("--- Slide {n} ---\n{}\n\n", text.trim()));
    }
    Ok(out.trim_end().to_string())
}

/// Each sheet as tab-separated rows under its name.
fn sheets(p: &Path) -> Result<String, String> {
    use calamine::Reader;
    let mut wb = calamine::open_workbook_auto(p).map_err(|e| format!("could not open this spreadsheet ({e})"))?;
    let mut out = String::new();
    for name in wb.sheet_names() {
        let Ok(range) = wb.worksheet_range(&name) else { continue };
        out.push_str(&format!("--- Sheet: {name} ---\n"));
        let mut rows = 0;
        for row in range.rows() {
            if rows == SHEET_ROWS {
                out.push_str(&format!("…(only the first {SHEET_ROWS} rows)\n"));
                break;
            }
            let cells: Vec<String> = row.iter().map(|c| c.to_string().replace(['\t', '\n', '\r'], " ")).collect();
            out.push_str(cells.join("\t").trim_end());
            out.push('\n');
            rows += 1;
        }
        out.push('\n');
    }
    Ok(out.trim_end().to_string())
}

/// The words in WordprocessingML/DrawingML: text runs `<ns:t>`, a line per
/// paragraph `</ns:p>`, tabs and line breaks. Everything else is skipped.
pub fn xml_text(xml: &str, ns: &str) -> String {
    let (t_open, t_close) = (format!("<{ns}:t"), format!("</{ns}:t>"));
    let (p_close, tab, br) = (format!("</{ns}:p>"), format!("<{ns}:tab"), format!("<{ns}:br"));
    let mut out = String::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        let tag_end = match rest.find('>') {
            Some(e) => e,
            None => break,
        };
        let tag = &rest[..=tag_end];
        // `<w:t>` or `<w:t xml:space="preserve">`, not `<w:tbl>` / `<w:tab/>`.
        let is_text = tag.starts_with(&t_open)
            && matches!(tag.as_bytes().get(t_open.len()), Some(b'>' | b' '))
            && !tag.ends_with("/>");
        if is_text {
            let body = &rest[tag_end + 1..];
            let end = body.find(&t_close).unwrap_or(body.len());
            out.push_str(&unescape(&body[..end]));
            rest = &body[end..];
            continue;
        }
        if tag.starts_with(&p_close) {
            out.push('\n');
        } else if tag.starts_with(&tab) && matches!(tag.as_bytes().get(tab.len()), Some(b'/' | b'>' | b' ')) {
            out.push('\t');
        } else if tag.starts_with(&br) && matches!(tag.as_bytes().get(br.len()), Some(b'/' | b'>' | b' ')) {
            out.push('\n');
        }
        rest = &rest[tag_end + 1..];
    }
    out.trim().to_string()
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest.find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[path = "doc_text_tests.rs"]
mod tests;
