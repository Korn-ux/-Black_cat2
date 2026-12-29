//! Fact & Build Verifier: checks done by code, not by a model, before the
//! critic sees the work. Each problem is a short English line the
//! specialist gets back to fix.

use quick_xml::events::Event;
use quick_xml::Reader;

/// Shorter than this is not a finished piece of work.
const MIN_CHARS: usize = 40;
/// Notes are capped at tools::notes::NOTE_MAX; keep room for the header.
pub const MAX_CHARS: usize = 18_000;

/// Problems found in a draft (empty = it passes).
pub fn check(draft: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let n = draft.trim().chars().count();
    if n < MIN_CHARS {
        problems.push("The work is empty or far too short: deliver the finished piece itself.".to_string());
    }
    if n > MAX_CHARS {
        problems.push(format!("The work is {n} characters; it must fit in {MAX_CHARS}. Shorten it."));
    }
    if draft.matches("```").count() % 2 == 1 {
        problems.push("A ``` code block is not closed.".to_string());
    }
    for (i, svg) in svg_blocks(draft).iter().enumerate() {
        if let Err(e) = check_svg(svg) {
            problems.push(format!("SVG drawing {} is not valid: {e}.", i + 1));
        }
    }
    problems
}

/// The SVG drawings in a draft: ```svg blocks, or a bare <svg>…</svg>.
fn svg_blocks(draft: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = draft;
    while let Some(start) = rest.find("```svg") {
        let body = &rest[start + 6..];
        let Some(end) = body.find("```") else { break };
        out.push(body[..end].trim().to_string());
        rest = &body[end + 3..];
    }
    if out.is_empty() {
        if let (Some(a), Some(b)) = (draft.find("<svg"), draft.rfind("</svg>")) {
            if a < b {
                out.push(draft[a..b + 6].to_string());
            }
        }
    }
    out
}

/// Well-formed XML whose root is <svg>.
pub fn check_svg(svg: &str) -> Result<(), String> {
    let mut reader = Reader::from_str(svg);
    let mut depth = 0usize;
    let mut root = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if depth == 0 {
                    root.get_or_insert_with(|| e.local_name().into_inner().to_string());
                }
                depth += 1;
            }
            Ok(Event::Empty(e)) if depth == 0 => {
                root.get_or_insert_with(|| e.local_name().into_inner().to_string());
            }
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("XML error at byte {}: {e}", reader.error_position())),
        }
    }
    if depth != 0 {
        return Err("a tag is not closed".into());
    }
    match root.as_deref() {
        Some("svg") => Ok(()),
        Some(other) => Err(format!("the root element is <{other}>, not <svg>")),
        None => Err("there is no <svg> element".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><g id="Layer-1"><rect width="5" height="5"/></g></svg>"#;

    #[test]
    fn a_finished_piece_passes() {
        let draft = format!("# ໂລໂກ້ Black Cat\n\nແບບທີ 1:\n\n```svg\n{GOOD}\n```\n\nໃຊ້ສີມ່ວງເປັນຫຼັກ.");
        assert_eq!(check(&draft), Vec::<String>::new());
    }

    #[test]
    fn empty_long_and_unclosed_work_is_sent_back() {
        assert!(check("ok")[0].contains("too short"));
        assert!(check(&"ກ".repeat(MAX_CHARS + 1)).iter().any(|p| p.contains("Shorten")));
        let open = "Here is the code, it does everything you asked for:\n```rust\nfn main() {}";
        assert!(check(open).iter().any(|p| p.contains("not closed")));
    }

    #[test]
    fn broken_svg_is_caught() {
        assert!(check_svg(GOOD).is_ok());
        assert!(check_svg(r#"<svg><g><rect/></svg>"#).is_err(), "mismatched end tag");
        assert!(check_svg(r#"<svg><g>"#).is_err(), "unclosed");
        assert!(check_svg(r#"<html><body/></html>"#).unwrap_err().contains("<html>"));
        let draft = "A drawing for the settings page:\n\n<svg viewBox=\"0 0 4 4\"><circle r=\"2\"></svg>\n\nDone.";
        assert!(check(draft).iter().any(|p| p.contains("SVG drawing 1")));
    }
}
