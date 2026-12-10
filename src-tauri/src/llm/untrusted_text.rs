//! Text from outside the app (patch notes, PoB data strings, poe.ninja, model output) is data:
//! strip invisible/control characters that can hide instructions, cap its length, and wrap it
//! in a delimiter the text itself cannot close (audit A4).

/// Bidi overrides/isolates, zero-width and BOM characters.
fn is_invisible(c: char) -> bool {
    // Also variation selectors, Unicode tag characters ("ASCII smuggling") and fillers.
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{180E}'
        | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}'
        | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}'
        | '\u{E0000}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Keep printable text, newlines and tabs; at most `max_chars` characters (marked when cut).
pub fn sanitize(s: &str, max_chars: usize) -> String {
    let mut out: String = s
        .chars()
        .filter(|&c| (c == '\n' || c == '\t' || !c.is_control()) && !is_invisible(c))
        .take(max_chars + 1)
        .collect();
    if out.chars().count() > max_chars {
        out = out.chars().take(max_chars).collect();
        out.push_str(" [truncated]");
    }
    out
}

/// `<data source="label">…</data>`; `<` and `>` inside are escaped.
pub fn delimit(label: &str, s: &str, max_chars: usize) -> String {
    let label: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    // Angle brackets are escaped, so no tag in any case can close the block (review H3).
    let body = sanitize(s, max_chars)
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!("<data source=\"{label}\">\n{body}\n</data>")
}
