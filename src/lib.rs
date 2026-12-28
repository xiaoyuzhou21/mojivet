//! mojivet core: Chinese CSV encoding / mojibake check, long-number and
//! formula-injection audit, and a safe `fix` rewrite.
//!
//! Privacy invariant: findings carry row, column, type and a masked
//! preview only. A full long number (ID card, bank card, phone) is
//! never echoed into a report.

use std::fmt::Write as _;

pub mod i18n;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: String,
    /// "info" | "warn" | "high". Anything above info fails `check`.
    pub severity: String,
    /// 1-based row, when the finding is tied to a cell/row.
    pub row: Option<usize>,
    /// 1-based column, when the finding is tied to a cell.
    pub col: Option<usize>,
    /// Masked preview, never the full sensitive value.
    pub masked: Option<String>,
    pub message: String,
}

impl Finding {
    fn new(kind: &str, severity: &str, message: impl Into<String>) -> Self {
        Finding {
            kind: kind.to_string(),
            severity: severity.to_string(),
            row: None,
            col: None,
            masked: None,
            message: message.into(),
        }
    }
    fn cell(kind: &str, severity: &str, row: usize, col: usize, cell: &str, msg: &str) -> Self {
        Finding {
            kind: kind.to_string(),
            severity: severity.to_string(),
            row: Some(row),
            col: Some(col),
            masked: Some(mask(cell)),
            message: msg.to_string(),
        }
    }
    pub fn is_risk(&self) -> bool {
        self.severity != "info"
    }
}

#[derive(Debug, Clone)]
pub struct Report {
    pub encoding: String,
    /// "high" | "medium" | "low" -- GBK/Big5 separation is heuristic.
    pub encoding_confidence: String,
    pub delimiter: char,
    pub rows: usize,
    pub cols: usize,
    pub findings: Vec<Finding>,
    /// Decoded text and parsed records (internal, for `fix`).
    pub text: String,
    pub records: Vec<Vec<String>>,
}

impl Report {
    pub fn has_risk(&self) -> bool {
        self.findings.iter().any(|f| f.is_risk())
    }
    pub fn verdict(&self) -> &'static str {
        if self.has_risk() {
            "risks-found"
        } else {
            "clean"
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub row: usize,
    pub col: usize,
    pub kind: String,
    pub action: String,
}

#[derive(Debug, Clone)]
pub struct FixOutcome {
    pub output: Vec<u8>,
    pub report: Report,
    pub changes: Vec<Change>,
    /// Findings `fix` cannot repair (already-damaged values, mojibake
    /// already baked into the text). Precision already lost stays lost.
    pub unfixable: Vec<Finding>,
    /// Findings that make `fix` refuse to produce output at all
    /// (empty file, ragged rows): writing a "fixed" file for those
    /// would be a false success. When non-empty, `output` is empty
    /// and the CLI exits 2 without creating or overwriting `--out`.
    pub blocked: Vec<Finding>,
}

/// Mask a cell value for reporting: keep a hint, never the whole value.
/// `13800138000` -> `138***00`; short values -> first char + `***`.
pub fn mask(cell: &str) -> String {
    let chars: Vec<char> = cell.chars().collect();
    if chars.len() > 7 {
        let head: String = chars[..3].iter().collect();
        let tail: String = chars[chars.len() - 2..].iter().collect();
        format!("{head}***{tail}")
    } else if let Some(first) = chars.first() {
        format!("{first}***")
    } else {
        "***".to_string()
    }
}

// ---------------------------------------------------------------------------
// Encoding detection / decoding
// ---------------------------------------------------------------------------

const SIMPLIFIED_HINTS: &str =
    "这国时为来对开关系现实发进过还个们么点无长门问间关东车马龙书语话读谁课谢认识证试诚该详达运远连选逊递逻邓郑邻郁郸";
const TRADITIONAL_HINTS: &str =
    "這國時為來對開關係現實發進過還個們麼點無長門問間關東車馬龍書語話讀誰課謝認識證試誠該詳達運遠連選遜遞邏鄧鄭鄰鬱鄲";

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len() / 2);
    let mut chunks = bytes.chunks_exact(2);
    for pair in &mut chunks {
        units.push(if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        });
    }
    String::from_utf16_lossy(&units)
}

/// Score a candidate decoding; lower is better. Replacement characters
/// dominate, distinctive simplified/traditional characters break ties.
fn decode_score(text: &str, hints: &str) -> i64 {
    let replacements = text.chars().filter(|&c| c == '\u{fffd}').count() as i64;
    let controls = text
        .chars()
        .filter(|&c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
        .count() as i64;
    let hint_hits = text.chars().filter(|c| hints.contains(*c)).count() as i64;
    replacements * 20 + controls * 5 - hint_hits
}

struct Decoded {
    text: String,
    encoding: String,
    confidence: String,
}

fn decode(bytes: &[u8]) -> Decoded {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return Decoded {
            text: String::from_utf8_lossy(rest).into_owned(),
            encoding: "utf-8-bom".to_string(),
            confidence: "high".to_string(),
        };
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Decoded {
            text: decode_utf16(rest, true),
            encoding: "utf-16le".to_string(),
            confidence: "high".to_string(),
        };
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Decoded {
            text: decode_utf16(rest, false),
            encoding: "utf-16be".to_string(),
            confidence: "high".to_string(),
        };
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        let ascii_only = text.is_ascii();
        return Decoded {
            text: text.to_string(),
            encoding: if ascii_only {
                "ascii".to_string()
            } else {
                "utf-8".to_string()
            },
            confidence: "high".to_string(),
        };
    }
    // Not valid UTF-8: GB18030 (GBK family) vs Big5, heuristically.
    // encoding_rs implements the WHATWG decoders for both.
    let (gb_text, _, gb_had_errors) = encoding_rs::GB18030.decode(bytes);
    let (big5_text, _, big5_had_errors) = encoding_rs::BIG5.decode(bytes);
    let gb_score = decode_score(&gb_text, SIMPLIFIED_HINTS);
    let big5_score = decode_score(&big5_text, TRADITIONAL_HINTS);
    let pick_gb = gb_score <= big5_score;
    let (text, encoding, winner_errors, loser_errors) = if pick_gb {
        (
            gb_text.into_owned(),
            "gb18030",
            gb_had_errors,
            big5_had_errors,
        )
    } else {
        (
            big5_text.into_owned(),
            "big5",
            big5_had_errors,
            gb_had_errors,
        )
    };
    // A clear score gap (distinctive simplified/traditional characters
    // on one side only) also earns "medium"; a near-tie stays "low".
    let score_gap = (gb_score - big5_score).abs();
    let confidence = if !winner_errors && (loser_errors || score_gap >= 3) {
        "medium"
    } else {
        // Both decode cleanly (or neither does): the label is a guess
        // between two CJK encodings and must be presented as such.
        "low"
    };
    Decoded {
        text,
        encoding: encoding.to_string(),
        confidence: confidence.to_string(),
    }
}

/// Signs that mojibake is already baked into the text itself (as opposed
/// to a merely non-UTF-8 file that `fix` can transcode cleanly).
fn mojibake_signs(text: &str) -> Vec<&'static str> {
    let mut signs = Vec::new();
    if text.contains('\u{fffd}') {
        signs.push("replacement-character");
    }
    if text.contains("锟斤拷") {
        signs.push("kun-jin-kao");
    }
    if text.contains("â€") || text.matches(['Ã', 'Â']).count() >= 2 {
        signs.push("utf8-as-latin1");
    }
    if text.chars().any(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)) {
        signs.push("private-use-area");
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        signs.push("control-characters");
    }
    signs
}

// ---------------------------------------------------------------------------
// CSV parsing
// ---------------------------------------------------------------------------

pub fn detect_delimiter(text: &str) -> char {
    let candidates = [',', '\t', ';', '|'];
    let mut best = ',';
    let mut best_score = 0usize;
    for cand in candidates {
        let mut lines_with = 0usize;
        let mut total = 0usize;
        for line in text.lines().take(20) {
            let mut in_quotes = false;
            let mut count = 0usize;
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '"' => {
                        if in_quotes && chars.peek() == Some(&'"') {
                            chars.next();
                        } else {
                            in_quotes = !in_quotes;
                        }
                    }
                    c if c == cand && !in_quotes => count += 1,
                    _ => {}
                }
            }
            if count > 0 {
                lines_with += 1;
                total += count;
            }
        }
        // Prefer delimiters that appear on many lines, then often.
        let score = lines_with * 100 + total;
        if score > best_score {
            best_score = score;
            best = cand;
        }
    }
    best
}

/// RFC 4180-style parse: quoted fields, `""` escapes, embedded newlines,
/// CRLF or LF. Returns records plus whether a quote was left unterminated.
pub fn parse_csv(text: &str, delimiter: char) -> (Vec<Vec<String>>, bool) {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut field_started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if !field_started => {
                in_quotes = true;
                field_started = true;
            }
            c if c == delimiter => {
                record.push(std::mem::take(&mut field));
                field_started = false;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                record.push(std::mem::take(&mut field));
                field_started = false;
                records.push(std::mem::take(&mut record));
            }
            '\n' => {
                record.push(std::mem::take(&mut field));
                field_started = false;
                records.push(std::mem::take(&mut record));
            }
            _ => {
                field.push(c);
                field_started = true;
            }
        }
    }
    let unterminated = in_quotes;
    if field_started || !record.is_empty() || !field.is_empty() {
        record.push(field);
        records.push(record);
    }
    // Drop trailing fully-empty records produced by final blank lines.
    while records
        .last()
        .is_some_and(|r| r.len() == 1 && r[0].is_empty())
        && records.len() > 1
    {
        records.pop();
    }
    (records, unterminated)
}

// ---------------------------------------------------------------------------
// Cell-level checks
// ---------------------------------------------------------------------------

fn is_plain_number(s: &str) -> bool {
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    let mut seen_digit = false;
    let mut seen_dot = false;
    for c in body.chars() {
        match c {
            '0'..='9' => seen_digit = true,
            '.' if !seen_dot => seen_dot = true,
            _ => return false,
        }
    }
    seen_digit
}

/// `="..."` text protection (what `fix` writes) and a leading apostrophe
/// are already-safe forms, not formula injection -- but only when the
/// cell is *exactly* one string literal. `="x"&SUM(1+2)&"y"` also starts
/// with `="` and ends with `"`, yet Excel evaluates the concatenation;
/// treating any `="..."`-shaped cell as safe was a bypass. Inside the
/// literal, `""` is an escaped quote; a lone `"` must be the final char.
fn is_protected(cell: &str) -> bool {
    let t = cell.trim();
    if t.starts_with('\'') {
        return true;
    }
    let Some(inner) = t.strip_prefix("=\"") else {
        return false;
    };
    let chars: Vec<char> = inner.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            if i + 1 < chars.len() && chars[i + 1] == '"' {
                i += 2; // escaped quote inside the literal
            } else {
                // Closing quote: safe only if it ends the cell.
                return i == chars.len() - 1;
            }
        } else {
            i += 1;
        }
    }
    false // never closed
}

/// A phone number written with its country code, grouped or not:
/// `+8613800138000`, `+86 138 0013 8000`, `+44 (20) 7123-4567`.
/// Excel drops the `+` (and may coerce the digits), so it belongs in
/// the long-number audit -- but it is data, not a formula, and must
/// not be reported as formula injection.
fn is_country_code_phone(t: &str) -> bool {
    phone_digit_count(t).is_some_and(|digits| digits >= 12)
}

/// Digits in a `+`-prefixed phone-shaped cell, or `None` if the cell
/// is not phone-shaped. Shorter phone shapes (`+86 138`) are not long
/// numbers, but they are still data, not formulas.
fn phone_digit_count(t: &str) -> Option<usize> {
    let rest = t.strip_prefix('+')?;
    let digits = rest.chars().filter(|c| c.is_ascii_digit()).count();
    (digits >= 7
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '(' | ')'))
        && rest.starts_with(|c: char| c.is_ascii_digit()))
    .then_some(digits)
}

fn formula_injection(cell: &str) -> bool {
    if is_protected(cell) {
        return false;
    }
    // Excel ignores leading spaces/tabs before a formula, so do we.
    let t = cell.trim_start_matches([' ', '\t', '\r', '\n', '\u{b}', '\u{c}', '\u{feff}']);
    if phone_digit_count(t).is_some() {
        return false;
    }
    let mut chars = t.chars();
    match chars.next() {
        Some('=') => chars.next().is_some(),
        Some('@') => chars
            .next()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '(' | '"')),
        Some('+') | Some('-') => {
            // Plain signed numbers are data; `+2+2`, `-cmd|...` and the
            // string-concatenation form `+"x"&SUM(1+2)` are not.
            !is_plain_number(t)
                && chars
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || matches!(c, '(' | '.' | '$' | '"'))
        }
        _ => false,
    }
}

fn long_number_kind(cell: &str) -> Option<&'static str> {
    let t = cell.trim();
    // A leading `-` does not save a long number: Excel coerces
    // `-1234567890123456` to a float and drops precision exactly like
    // the positive form. (It is still data, not formula injection --
    // `formula_injection` already exempts plain signed numbers.)
    let unsigned = t.strip_prefix('-').unwrap_or(t);
    if unsigned.len() >= 12 && unsigned.chars().all(|c| c.is_ascii_digit()) {
        return Some("long-number");
    }
    // Country-code phone numbers: the `+` is dropped by Excel and the
    // digits coerced, so protect them like any other long number.
    if is_country_code_phone(t) {
        return Some(if t.contains([' ', '-', '(', ')']) {
            "long-number-grouped"
        } else {
            "long-number"
        });
    }
    // Long decimals, including the `138001380001234.0` shape a float
    // round-trip leaves behind: a 12+ digit integer part already sits
    // at Excel's 15-significant-digit cliff, fraction or not.
    if let Some((int_part, frac_part)) = unsigned.split_once('.') {
        if int_part.len() >= 12
            && int_part.chars().all(|c| c.is_ascii_digit())
            && !frac_part.is_empty()
            && frac_part.chars().all(|c| c.is_ascii_digit())
        {
            return Some("long-number");
        }
    }
    // Grouped digits such as a bank card written `6222 0202 1234 5678`:
    // Excel still coerces some grouped forms and drops precision.
    if t.contains([' ', '-'])
        && t.chars()
            .all(|c| c.is_ascii_digit() || c == ' ' || c == '-')
        && t.chars().filter(|c| c.is_ascii_digit()).count() >= 12
        && t.starts_with(|c: char| c.is_ascii_digit())
    {
        return Some("long-number-grouped");
    }
    None
}

fn leading_zero(cell: &str) -> bool {
    let t = cell.trim();
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() < 2 || !digits.starts_with('0') {
        return false;
    }
    // `00123` and `00123.45` lose the zeros in Excel; `0.5` does not.
    let rest = &t[digits.len()..];
    rest.is_empty()
        || (rest.starts_with('.')
            && rest[1..].chars().all(|c| c.is_ascii_digit())
            && !rest[1..].is_empty()
            && digits != "0")
}

fn scientific_notation(cell: &str) -> bool {
    let t = cell.trim();
    let Some((mantissa, exponent)) = t.split_once(['e', 'E']) else {
        return false;
    };
    if !is_plain_number(mantissa) || mantissa.starts_with(['+', '-']) {
        return false;
    }
    // Only a large positive exponent looks like a long number Excel
    // already chewed up (`1.38E+16`). Small or negative exponents
    // (`1e5`, `3.2E4`, `1.2E-5`) are ordinary scientific notation a
    // user wrote on purpose; flagging them as damaged was a false
    // positive that also made `fix` report them unfixable.
    match exponent.parse::<i32>() {
        Ok(exp) => exp >= 11,
        Err(_) => false,
    }
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn date_shape(cell: &str) -> Option<&'static str> {
    let t = cell.trim();
    let lower = t.to_ascii_lowercase();
    // Gene-symbol style: SEPT2 / MARCH1 become dates in Excel.
    for gene in [
        "sept", "march", "dec", "oct", "nov", "feb", "jan", "apr", "jun", "jul", "aug", "sep",
        "mar",
    ] {
        if let Some(rest) = lower.strip_prefix(gene) {
            if !rest.is_empty() && rest.len() <= 2 && rest.chars().all(|c| c.is_ascii_digit()) {
                return Some("date-shape-gene");
            }
        }
    }
    // 2-Mar / Mar-2 / 2-March
    if let Some((a, b)) = lower.split_once('-') {
        let a_is_day = !a.is_empty() && a.len() <= 2 && a.chars().all(|c| c.is_ascii_digit());
        let b_is_day = !b.is_empty() && b.len() <= 2 && b.chars().all(|c| c.is_ascii_digit());
        let a_is_month = MONTHS.iter().any(|m| a.starts_with(m) && a.len() <= 9);
        let b_is_month = MONTHS.iter().any(|m| b.starts_with(m) && b.len() <= 9);
        if (a_is_day && b_is_month) || (a_is_month && b_is_day) {
            return Some("date-shape-month-name");
        }
    }
    // Chinese month/day: 3月5日 is converted to a date by Excel.
    if let Some((m, rest)) = t.split_once('月') {
        if let Some(d) = rest.strip_suffix('日') {
            if !m.is_empty()
                && m.len() <= 2
                && m.chars().all(|c| c.is_ascii_digit())
                && !d.is_empty()
                && d.len() <= 2
                && d.chars().all(|c| c.is_ascii_digit())
            {
                return Some("date-shape-cn");
            }
        }
    }
    // Numeric shapes: 1/2, 12-3, 1/2/24 (ambiguous, warn) and
    // 2024/1/2 (Excel still reformats it, info only).
    for sep in ['/', '-'] {
        let parts: Vec<&str> = t.split(sep).collect();
        if parts.len() == 2 || parts.len() == 3 {
            let numeric = parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
            if numeric {
                if parts[0].len() == 4 && parts.len() == 3 {
                    return Some("date-shape-iso-like");
                }
                if parts[0].len() <= 2 && parts[1].len() <= 2 {
                    return Some("date-shape-ambiguous");
                }
            }
        }
    }
    None
}

/// Classify one cell. Returns findings for that cell (usually 0 or 1).
fn check_cell(cell: &str, row: usize, col: usize) -> Vec<Finding> {
    let mut out = Vec::new();
    if cell.trim().is_empty() || is_protected(cell) {
        return out;
    }
    if formula_injection(cell) {
        out.push(Finding::cell(
            "formula-injection",
            "high",
            row,
            col,
            cell,
            "cell starts with =, +, - or @ and Excel may run it as a formula",
        ));
        return out;
    }
    if scientific_notation(cell) {
        out.push(Finding::cell(
            "scientific-notation-damaged",
            "high",
            row,
            col,
            cell,
            "scientific notation: trailing digits were probably already lost; mojivet cannot recover precision that is gone",
        ));
        return out;
    }
    if let Some(kind) = long_number_kind(cell) {
        out.push(Finding::cell(
            kind,
            "warn",
            row,
            col,
            cell,
            "12+ digit number: Excel keeps only 15 significant digits and may show scientific notation",
        ));
        return out;
    }
    if leading_zero(cell) {
        out.push(Finding::cell(
            "leading-zero",
            "warn",
            row,
            col,
            cell,
            "leading zero will be dropped when Excel opens this as a number",
        ));
        return out;
    }
    if let Some(kind) = date_shape(cell) {
        let severity = if kind == "date-shape-iso-like" {
            "info"
        } else {
            "warn"
        };
        out.push(Finding::cell(
            kind,
            severity,
            row,
            col,
            cell,
            "date-shaped text: Excel may silently convert it to a date",
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// analyze / fix
// ---------------------------------------------------------------------------

pub fn analyze(bytes: &[u8]) -> Report {
    let decoded = decode(bytes);
    let text = decoded.text;
    let delimiter = detect_delimiter(&text);
    let (records, unterminated) = parse_csv(&text, delimiter);
    let cols = records.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut findings: Vec<Finding> = Vec::new();

    if bytes.is_empty() || text.trim().is_empty() {
        findings.push(Finding::new(
            "empty-file",
            "warn",
            "file is empty or whitespace only",
        ));
    }
    match decoded.encoding.as_str() {
        "utf-8" => findings.push(Finding::new(
            "utf8-without-bom",
            "warn",
            "UTF-8 without BOM: Windows Excel may guess the wrong encoding and show mojibake",
        )),
        "gb18030" | "big5" => findings.push(Finding::new(
            "non-utf8-encoding",
            "warn",
            format!(
                "detected {} ({} confidence, heuristic): tools expecting UTF-8 will show mojibake",
                decoded.encoding, decoded.confidence
            ),
        )),
        "utf-16le" | "utf-16be" => findings.push(Finding::new(
            "non-utf8-encoding",
            "warn",
            format!("detected {}: many CSV tools expect UTF-8", decoded.encoding),
        )),
        _ => {}
    }
    let signs = mojibake_signs(&text);
    if !signs.is_empty() {
        findings.push(Finding::new(
            "mojibake-suspected",
            "high",
            format!(
                "mojibake signs already in the text ({}); transcoding alone will not repair it",
                signs.join(", ")
            ),
        ));
    }
    if delimiter != ',' {
        let name = match delimiter {
            '\t' => "tab",
            ';' => "semicolon",
            '|' => "pipe",
            _ => "other",
        };
        findings.push(Finding::new(
            "non-comma-delimiter",
            "info",
            format!("delimiter looks like {name}, not comma"),
        ));
    }
    if unterminated {
        findings.push(Finding::new(
            "unterminated-quote",
            "warn",
            "a quoted field is never closed; rows after it may be merged",
        ));
    }
    if let Some(header) = records.first() {
        let expected = header.len();
        for (i, record) in records.iter().enumerate().skip(1) {
            let blank = record.len() == 1 && record[0].trim().is_empty();
            if !blank && record.len() != expected {
                let mut f = Finding::new(
                    "ragged-row",
                    "warn",
                    format!("row has {} fields, header has {expected}", record.len()),
                );
                f.row = Some(i + 1);
                findings.push(f);
            }
        }
    }
    for (i, record) in records.iter().enumerate() {
        for (j, cell) in record.iter().enumerate() {
            findings.extend(check_cell(cell, i + 1, j + 1));
        }
    }

    Report {
        encoding: decoded.encoding,
        encoding_confidence: decoded.confidence,
        delimiter,
        rows: records.len(),
        cols,
        findings,
        text,
        records,
    }
}

fn protect_as_text(cell: &str) -> String {
    // Excel text formula: ="00123" displays the digits verbatim.
    format!("=\"{}\"", cell.trim().replace('"', "\"\""))
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// Rewrite as UTF-8 BOM + comma CSV + CRLF, protecting long numbers,
/// leading zeros and date-shaped text as `="..."`, and neutralising
/// formula injection with a leading apostrophe. Already-damaged values
/// (scientific notation, baked-in mojibake) are reported, not invented.
pub fn fix(bytes: &[u8]) -> FixOutcome {
    let report = analyze(bytes);
    let mut changes: Vec<Change> = Vec::new();
    let mut unfixable: Vec<Finding> = Vec::new();
    let mut blocked: Vec<Finding> = Vec::new();
    for f in &report.findings {
        if matches!(
            f.kind.as_str(),
            "scientific-notation-damaged" | "mojibake-suspected" | "unterminated-quote"
        ) {
            unfixable.push(f.clone());
        }
        if matches!(f.kind.as_str(), "empty-file" | "ragged-row") {
            blocked.push(f.clone());
        }
    }
    if !blocked.is_empty() {
        // Refuse: an empty or ragged input has no honest "fixed"
        // output. Produce no bytes so no caller can write a
        // misleading file and report success.
        return FixOutcome {
            output: Vec::new(),
            report,
            changes,
            unfixable,
            blocked,
        };
    }

    let mut out_records: Vec<Vec<String>> = Vec::with_capacity(report.records.len());
    for (i, record) in report.records.iter().enumerate() {
        let mut out_record = Vec::with_capacity(record.len());
        for (j, cell) in record.iter().enumerate() {
            let (row, col) = (i + 1, j + 1);
            let cell_findings = check_cell(cell, row, col);
            let mut new_cell = cell.clone();
            for f in &cell_findings {
                match f.kind.as_str() {
                    "formula-injection" => {
                        new_cell = format!("'{cell}");
                        changes.push(Change {
                            row,
                            col,
                            kind: f.kind.clone(),
                            action: "prefix-apostrophe".to_string(),
                        });
                    }
                    "long-number" | "long-number-grouped" | "leading-zero" => {
                        new_cell = protect_as_text(cell);
                        changes.push(Change {
                            row,
                            col,
                            kind: f.kind.clone(),
                            action: "protect-as-text".to_string(),
                        });
                    }
                    k if k.starts_with("date-shape") && f.severity != "info" => {
                        new_cell = protect_as_text(cell);
                        changes.push(Change {
                            row,
                            col,
                            kind: f.kind.clone(),
                            action: "protect-as-text".to_string(),
                        });
                    }
                    _ => {}
                }
            }
            out_record.push(new_cell);
        }
        out_records.push(out_record);
    }

    let mut text = String::from("\u{feff}");
    for record in &out_records {
        let fields: Vec<String> = record.iter().map(|f| csv_escape(f)).collect();
        text.push_str(&fields.join(","));
        text.push_str("\r\n");
    }
    FixOutcome {
        output: text.into_bytes(),
        report,
        changes,
        unfixable,
        blocked,
    }
}

// ---------------------------------------------------------------------------
// JSON (hand-written; no serde, to keep the dependency count at one)
// ---------------------------------------------------------------------------

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

fn finding_json(f: &Finding) -> String {
    let row = f.row.map_or("null".to_string(), |v| v.to_string());
    let col = f.col.map_or("null".to_string(), |v| v.to_string());
    let masked = f
        .masked
        .as_ref()
        .map_or("null".to_string(), |m| format!("\"{}\"", json_escape(m)));
    format!(
        "{{\"kind\":\"{}\",\"severity\":\"{}\",\"row\":{},\"col\":{},\"masked\":{},\"message\":\"{}\"}}",
        json_escape(&f.kind),
        json_escape(&f.severity),
        row,
        col,
        masked,
        json_escape(&f.message)
    )
}

fn delimiter_name(d: char) -> &'static str {
    match d {
        ',' => "comma",
        '\t' => "tab",
        ';' => "semicolon",
        '|' => "pipe",
        _ => "other",
    }
}

pub fn report_json(report: &Report, file_label: &str) -> String {
    let findings: Vec<String> = report.findings.iter().map(finding_json).collect();
    format!(
        "{{\"tool\":\"mojivet\",\"version\":\"{}\",\"file\":\"{}\",\"encoding\":\"{}\",\"encoding_confidence\":\"{}\",\"delimiter\":\"{}\",\"rows\":{},\"cols\":{},\"verdict\":\"{}\",\"findings\":[{}]}}",
        env!("CARGO_PKG_VERSION"),
        json_escape(file_label),
        json_escape(&report.encoding),
        json_escape(&report.encoding_confidence),
        delimiter_name(report.delimiter),
        report.rows,
        report.cols,
        report.verdict(),
        findings.join(",")
    )
}

pub fn fix_json(outcome: &FixOutcome, file_label: &str, out_label: &str) -> String {
    let changes: Vec<String> = outcome
        .changes
        .iter()
        .map(|c| {
            format!(
                "{{\"row\":{},\"col\":{},\"kind\":\"{}\",\"action\":\"{}\"}}",
                c.row,
                c.col,
                json_escape(&c.kind),
                json_escape(&c.action)
            )
        })
        .collect();
    let unfixable: Vec<String> = outcome.unfixable.iter().map(finding_json).collect();
    let blocked: Vec<String> = outcome.blocked.iter().map(finding_json).collect();
    format!(
        "{{\"tool\":\"mojivet\",\"version\":\"{}\",\"file\":\"{}\",\"out\":\"{}\",\"written\":{},\"encoding_from\":\"{}\",\"encoding_to\":\"utf-8-bom\",\"delimiter_from\":\"{}\",\"delimiter_to\":\"comma\",\"rows\":{},\"cols\":{},\"changes\":[{}],\"unfixable\":[{}],\"blocked\":[{}]}}",
        env!("CARGO_PKG_VERSION"),
        json_escape(file_label),
        json_escape(out_label),
        outcome.blocked.is_empty(),
        json_escape(&outcome.report.encoding),
        delimiter_name(outcome.report.delimiter),
        outcome.report.rows,
        outcome.report.cols,
        changes.join(","),
        unfixable.join(","),
        blocked.join(",")
    )
}

/// Minimal JSON value + parser, just enough for MCP JSON-RPC over stdio.
pub mod json {
    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Number(f64),
        String(String),
        Array(Vec<Value>),
        Object(Vec<(String, Value)>),
    }

    impl Value {
        pub fn get(&self, key: &str) -> Option<&Value> {
            match self {
                Value::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }
        pub fn as_str(&self) -> Option<&str> {
            match self {
                Value::String(s) => Some(s),
                _ => None,
            }
        }
        /// Render an id value back out (number, string or null).
        pub fn to_json(&self) -> String {
            match self {
                Value::Null => "null".to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => {
                    if n.fract() == 0.0 && n.abs() < 9.0e15 {
                        format!("{}", *n as i64)
                    } else {
                        format!("{n}")
                    }
                }
                Value::String(s) => format!("\"{}\"", super::json_escape(s)),
                Value::Array(items) => {
                    let parts: Vec<String> = items.iter().map(|v| v.to_json()).collect();
                    format!("[{}]", parts.join(","))
                }
                Value::Object(pairs) => {
                    let parts: Vec<String> = pairs
                        .iter()
                        .map(|(k, v)| format!("\"{}\":{}", super::json_escape(k), v.to_json()))
                        .collect();
                    format!("{{{}}}", parts.join(","))
                }
            }
        }
    }

    pub fn parse(input: &str) -> Option<Value> {
        let bytes: Vec<char> = input.chars().collect();
        let mut pos = 0usize;
        let value = parse_value(&bytes, &mut pos)?;
        skip_ws(&bytes, &mut pos);
        if pos == bytes.len() {
            Some(value)
        } else {
            None
        }
    }

    fn skip_ws(chars: &[char], pos: &mut usize) {
        while *pos < chars.len() && chars[*pos].is_whitespace() {
            *pos += 1;
        }
    }

    fn parse_value(chars: &[char], pos: &mut usize) -> Option<Value> {
        skip_ws(chars, pos);
        match chars.get(*pos)? {
            '{' => {
                *pos += 1;
                let mut pairs = Vec::new();
                skip_ws(chars, pos);
                if chars.get(*pos) == Some(&'}') {
                    *pos += 1;
                    return Some(Value::Object(pairs));
                }
                loop {
                    let key = match parse_value(chars, pos)? {
                        Value::String(s) => s,
                        _ => return None,
                    };
                    skip_ws(chars, pos);
                    if chars.get(*pos) != Some(&':') {
                        return None;
                    }
                    *pos += 1;
                    let value = parse_value(chars, pos)?;
                    pairs.push((key, value));
                    skip_ws(chars, pos);
                    match chars.get(*pos)? {
                        ',' => *pos += 1,
                        '}' => {
                            *pos += 1;
                            return Some(Value::Object(pairs));
                        }
                        _ => return None,
                    }
                }
            }
            '[' => {
                *pos += 1;
                let mut items = Vec::new();
                skip_ws(chars, pos);
                if chars.get(*pos) == Some(&']') {
                    *pos += 1;
                    return Some(Value::Array(items));
                }
                loop {
                    items.push(parse_value(chars, pos)?);
                    skip_ws(chars, pos);
                    match chars.get(*pos)? {
                        ',' => *pos += 1,
                        ']' => {
                            *pos += 1;
                            return Some(Value::Array(items));
                        }
                        _ => return None,
                    }
                }
            }
            '"' => parse_string(chars, pos).map(Value::String),
            't' => parse_lit(chars, pos, "true", Value::Bool(true)),
            'f' => parse_lit(chars, pos, "false", Value::Bool(false)),
            'n' => parse_lit(chars, pos, "null", Value::Null),
            _ => parse_number(chars, pos),
        }
    }

    fn parse_lit(chars: &[char], pos: &mut usize, lit: &str, value: Value) -> Option<Value> {
        for expected in lit.chars() {
            if chars.get(*pos) != Some(&expected) {
                return None;
            }
            *pos += 1;
        }
        Some(value)
    }

    fn parse_number(chars: &[char], pos: &mut usize) -> Option<Value> {
        let start = *pos;
        while *pos < chars.len() && matches!(chars[*pos], '-' | '+' | '.' | 'e' | 'E' | '0'..='9') {
            *pos += 1;
        }
        if start == *pos {
            return None;
        }
        let raw: String = chars[start..*pos].iter().collect();
        raw.parse::<f64>().ok().map(Value::Number)
    }

    fn parse_string(chars: &[char], pos: &mut usize) -> Option<String> {
        if chars.get(*pos) != Some(&'"') {
            return None;
        }
        *pos += 1;
        let mut out = String::new();
        loop {
            let c = *chars.get(*pos)?;
            *pos += 1;
            match c {
                '"' => return Some(out),
                '\\' => {
                    let esc = *chars.get(*pos)?;
                    *pos += 1;
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hi = parse_hex4(chars, pos)?;
                            if (0xD800..0xDC00).contains(&hi) {
                                // Surrogate pair.
                                if chars.get(*pos) == Some(&'\\')
                                    && chars.get(*pos + 1) == Some(&'u')
                                {
                                    *pos += 2;
                                    let lo = parse_hex4(chars, pos)?;
                                    let cp =
                                        0x10000 + ((hi - 0xD800) << 10) + lo.saturating_sub(0xDC00);
                                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                                } else {
                                    out.push('\u{fffd}');
                                }
                            } else {
                                out.push(char::from_u32(hi).unwrap_or('\u{fffd}'));
                            }
                        }
                        _ => return None,
                    }
                }
                c => out.push(c),
            }
        }
    }

    fn parse_hex4(chars: &[char], pos: &mut usize) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let digit = chars.get(*pos)?.to_digit(16)?;
            value = value * 16 + digit;
            *pos += 1;
        }
        Some(value)
    }
}

/// Decode standard base64 (for MCP `content_base64`). No external crate.
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let mut acc: u32 = 0;
        let mut n = 0;
        for &b in chunk {
            if b == b'=' {
                break;
            }
            acc = (acc << 6) | val(b)?;
            n += 1;
        }
        match n {
            4 => out.extend_from_slice(&acc.to_be_bytes()[1..]),
            3 => out.extend_from_slice(&(acc << 6).to_be_bytes()[1..3]),
            2 => out.push((acc >> 4) as u8),
            _ => return None,
        }
    }
    Some(out)
}
