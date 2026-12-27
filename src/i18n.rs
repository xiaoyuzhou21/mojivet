//! Interface language: `--lang zh|en` explicitly (anywhere in argv),
//! otherwise the locale (`LC_ALL` > `LC_MESSAGES` > `LANG`; the first
//! non-empty value containing `zh`, case-insensitive, means Chinese,
//! anything else English). Help, the human report and errors follow the
//! selected language; JSON field names and JSON `message` values stay
//! English for stable machine consumption.
//!
//! vet-family terms are shared across the tools: 体检 / 报告 / 警告 /
//! 严重 / 通过 / 修复建议.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

impl Lang {
    /// Parse an explicit `--lang` value: `zh`, `zh-CN`, `zh_CN.UTF-8`,
    /// `en`, `en-US`, …
    pub fn parse(value: &str) -> Option<Lang> {
        let v = value.trim().to_ascii_lowercase();
        if v == "zh" || v.starts_with("zh-") || v.starts_with("zh_") {
            Some(Lang::Zh)
        } else if v == "en" || v.starts_with("en-") || v.starts_with("en_") {
            Some(Lang::En)
        } else {
            None
        }
    }

    /// Locale detection from the environment, POSIX precedence: the
    /// first non-empty of LC_ALL, LC_MESSAGES, LANG decides.
    pub fn from_env() -> Lang {
        let get = |k: &str| std::env::var(k).ok();
        Self::detect(
            get("LC_ALL").as_deref(),
            get("LC_MESSAGES").as_deref(),
            get("LANG").as_deref(),
        )
    }

    pub fn detect(lc_all: Option<&str>, lc_messages: Option<&str>, lang: Option<&str>) -> Lang {
        for v in [lc_all, lc_messages, lang].into_iter().flatten() {
            let v = v.trim();
            if !v.is_empty() {
                return if v.to_ascii_lowercase().contains("zh") {
                    Lang::Zh
                } else {
                    Lang::En
                };
            }
        }
        Lang::En
    }

    pub fn is_zh(self) -> bool {
        self == Lang::Zh
    }

    /// Pick the string for the active language.
    pub fn t<'a>(self, en: &'a str, zh: &'a str) -> &'a str {
        if self.is_zh() {
            zh
        } else {
            en
        }
    }
}

/// Severity label for the human report. JSON keeps `info|warn|high`.
pub fn severity_label(severity: &str, lang: Lang) -> &'static str {
    match (severity, lang) {
        ("info", Lang::Zh) => "提示",
        ("warn", Lang::Zh) => "警告",
        ("high", Lang::Zh) => "严重",
        ("warn", Lang::En) => "warning",
        ("high", Lang::En) => "high",
        _ => "info",
    }
}

/// Encoding-confidence label for the human report.
pub fn confidence_label(confidence: &str, lang: Lang) -> String {
    if lang.is_zh() {
        match confidence {
            "high" => "高".to_string(),
            "medium" => "中".to_string(),
            "low" => "低".to_string(),
            other => other.to_string(),
        }
    } else {
        confidence.to_string()
    }
}

/// Delimiter name for the human report.
pub fn delimiter_label(delimiter: char, lang: Lang) -> &'static str {
    match (delimiter, lang) {
        (',', Lang::Zh) => "逗号",
        ('\t', Lang::Zh) => "Tab",
        (';', Lang::Zh) => "分号",
        ('|', Lang::Zh) => "竖线",
        (',', Lang::En) => "comma",
        ('\t', Lang::En) => "tab",
        (';', Lang::En) => "semicolon",
        ('|', Lang::En) => "pipe",
        (_, Lang::Zh) => "其他",
        (_, Lang::En) => "other",
    }
}

/// `fix` change-action label for the human report. JSON keeps the
/// English action token.
pub fn action_label(action: &str, lang: Lang) -> String {
    if lang.is_zh() {
        match action {
            "prefix-apostrophe" => "加 ' 前缀中和公式注入".to_string(),
            "protect-as-text" => "用 =\"...\" 文本保护".to_string(),
            other => other.to_string(),
        }
    } else {
        action.to_string()
    }
}

fn sign_zh(sign: &str) -> &str {
    match sign {
        "replacement-character" => "替换字符 �",
        "kun-jin-kao" => "锟斤拷",
        "utf8-as-latin1" => "UTF-8 被按 Latin-1 解的痕迹",
        "private-use-area" => "私用区字符",
        "control-characters" => "控制字符",
        other => other,
    }
}

/// Chinese rendering of a finding message. `kind` selects the template;
/// dynamic parts (encoding name, confidence, field counts, delimiter,
/// mojibake signs) are carried over from the English message, which
/// remains the JSON-stable original.
pub fn translate_zh(kind: &str, msg: &str) -> String {
    match kind {
        "empty-file" => "文件为空或只有空白".into(),
        "utf8-without-bom" => "UTF-8 无 BOM：Windows Excel 可能猜错编码，打开满屏乱码".into(),
        "non-utf8-encoding" => {
            // detected {enc} ({conf} confidence, heuristic): tools …
            // detected {enc}: many CSV tools expect UTF-8
            let rest = msg.strip_prefix("detected ").unwrap_or(msg);
            if let Some((enc, tail)) = rest.split_once(" (") {
                let conf = tail.split_whitespace().next().unwrap_or("");
                format!(
                    "检测为 {enc}（置信度{}，启发式判断）：按 UTF-8 打开的工具会看到乱码",
                    confidence_label(conf, Lang::Zh)
                )
            } else {
                let enc = rest.split(':').next().unwrap_or(rest);
                format!("检测为 {enc}：很多 CSV 工具默认按 UTF-8 读")
            }
        }
        "mojibake-suspected" => {
            // mojibake signs already in the text ({signs}); transcoding …
            let signs = msg
                .split_once('(')
                .and_then(|(_, r)| r.split_once(')'))
                .map(|(s, _)| s.split(", ").map(sign_zh).collect::<Vec<_>>().join("、"))
                .unwrap_or_default();
            format!("文本里已有乱码迹象（{signs}）；只转码修不回来")
        }
        "non-comma-delimiter" => {
            // delimiter looks like {name}, not comma
            let name = msg
                .strip_prefix("delimiter looks like ")
                .and_then(|r| r.strip_suffix(", not comma"))
                .unwrap_or("");
            let zh = match name {
                "tab" => "Tab",
                "semicolon" => "分号",
                "pipe" => "竖线",
                _ => "其他字符",
            };
            format!("分隔符看起来是{zh}，不是逗号")
        }
        "unterminated-quote" => "有引号字段没有闭合，后面的行可能被合并".into(),
        "ragged-row" => {
            // row has {n} fields, header has {m}
            let nums: Vec<&str> = msg
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .collect();
            if nums.len() == 2 {
                format!("本行有 {} 列，表头有 {} 列，列数不一致", nums[0], nums[1])
            } else {
                "列数与表头不一致".into()
            }
        }
        "formula-injection" => "单元格以 =、+、- 或 @ 开头，Excel 可能把它当公式执行".into(),
        "scientific-notation-damaged" => {
            "科学计数：尾数精度大概率已丢，mojivet 无法恢复已丢失的精度".into()
        }
        "long-number" | "long-number-grouped" => {
            "12 位以上长数字：Excel 只保留 15 位有效数字，还可能显示成科学计数".into()
        }
        "leading-zero" => "前导零会被 Excel 当数字打开时丢掉".into(),
        k if k.starts_with("date-shape") => "日期形状文本：Excel 可能静默把它转成日期".into(),
        _ => msg.into(),
    }
}

/// Finding message in the active language.
pub fn message(kind: &str, msg: &str, lang: Lang) -> String {
    if lang.is_zh() {
        translate_zh(kind, msg)
    } else {
        msg.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_precedence_and_zh_detection() {
        assert_eq!(Lang::detect(None, None, Some("zh_CN.UTF-8")), Lang::Zh);
        assert_eq!(Lang::detect(None, None, Some("zh-Hans")), Lang::Zh);
        assert_eq!(Lang::detect(None, None, Some("ZH_TW")), Lang::Zh);
        assert_eq!(
            Lang::detect(None, Some("zh_TW.UTF-8"), Some("en_US.UTF-8")),
            Lang::Zh
        );
        // LC_ALL beats LANG, in both directions.
        assert_eq!(
            Lang::detect(Some("en_US.UTF-8"), None, Some("zh_CN.UTF-8")),
            Lang::En
        );
        assert_eq!(
            Lang::detect(Some("zh_CN.UTF-8"), None, Some("en_US.UTF-8")),
            Lang::Zh
        );
        // LC_MESSAGES beats LANG; empty values fall through.
        assert_eq!(
            Lang::detect(Some(""), Some("en_US.UTF-8"), Some("zh_CN.UTF-8")),
            Lang::En
        );
        assert_eq!(Lang::detect(Some(""), None, Some("zh_CN.UTF-8")), Lang::Zh);
        // Unset / C / POSIX / other locales mean English.
        assert_eq!(Lang::detect(None, None, None), Lang::En);
        assert_eq!(Lang::detect(None, None, Some("C.UTF-8")), Lang::En);
        assert_eq!(Lang::detect(None, None, Some("ja_JP.UTF-8")), Lang::En);
    }

    #[test]
    fn explicit_lang_parsing() {
        assert_eq!(Lang::parse("zh"), Some(Lang::Zh));
        assert_eq!(Lang::parse("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::parse("zh_CN.UTF-8"), Some(Lang::Zh));
        assert_eq!(Lang::parse("en"), Some(Lang::En));
        assert_eq!(Lang::parse("en-US"), Some(Lang::En));
        assert_eq!(Lang::parse("fr"), None);
        assert_eq!(Lang::parse(""), None);
    }

    #[test]
    fn every_finding_kind_has_a_chinese_message() {
        let cases = [
            ("empty-file", "file is empty or whitespace only"),
            (
                "utf8-without-bom",
                "UTF-8 without BOM: Windows Excel may guess the wrong encoding and show mojibake",
            ),
            (
                "non-utf8-encoding",
                "detected gb18030 (low confidence, heuristic): tools expecting UTF-8 will show mojibake",
            ),
            (
                "non-utf8-encoding",
                "detected utf-16le: many CSV tools expect UTF-8",
            ),
            (
                "mojibake-suspected",
                "mojibake signs already in the text (kun-jin-kao, replacement-character); transcoding alone will not repair it",
            ),
            (
                "non-comma-delimiter",
                "delimiter looks like tab, not comma",
            ),
            (
                "unterminated-quote",
                "a quoted field is never closed; rows after it may be merged",
            ),
            ("ragged-row", "row has 2 fields, header has 3"),
            (
                "formula-injection",
                "cell starts with =, +, - or @ and Excel may run it as a formula",
            ),
            (
                "scientific-notation-damaged",
                "scientific notation: trailing digits were probably already lost; mojivet cannot recover precision that is gone",
            ),
            (
                "long-number",
                "12+ digit number: Excel keeps only 15 significant digits and may show scientific notation",
            ),
            (
                "long-number-grouped",
                "12+ digit number: Excel keeps only 15 significant digits and may show scientific notation",
            ),
            (
                "leading-zero",
                "leading zero will be dropped when Excel opens this as a number",
            ),
            (
                "date-shape-ambiguous",
                "date-shaped text: Excel may silently convert it to a date",
            ),
            (
                "date-shape-iso-like",
                "date-shaped text: Excel may silently convert it to a date",
            ),
        ];
        for (kind, en) in cases {
            let zh = translate_zh(kind, en);
            assert!(
                zh.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "{kind}: no Chinese in {zh:?}"
            );
            assert_ne!(zh, en, "{kind} fell back to English");
        }
        // Dynamic parts survive translation.
        assert!(translate_zh(
            "non-utf8-encoding",
            "detected big5 (medium confidence, heuristic): tools expecting UTF-8 will show mojibake"
        )
        .contains("big5"));
        assert!(translate_zh("ragged-row", "row has 2 fields, header has 3").contains('2'));
        assert!(translate_zh(
            "mojibake-suspected",
            "mojibake signs already in the text (kun-jin-kao); transcoding alone will not repair it"
        )
        .contains("锟斤拷"));
    }
}
