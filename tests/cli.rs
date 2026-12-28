use std::io::Write;
use std::process::{Command, Stdio};

use mojivet::{analyze, base64_decode, fix, json, mask, report_json};

fn kinds(bytes: &[u8]) -> Vec<String> {
    analyze(bytes)
        .findings
        .iter()
        .map(|f| f.kind.clone())
        .collect()
}

#[test]
fn clean_ascii_csv_has_no_risk() {
    let report = analyze(b"name,score\nalice,90\nbob,85\n");
    assert_eq!(report.encoding, "ascii");
    assert!(!report.has_risk(), "{:?}", report.findings);
    assert_eq!(report.rows, 3);
    assert_eq!(report.cols, 2);
}

#[test]
fn utf8_bom_is_clean_and_utf8_without_bom_warns() {
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice("姓名,分数\n小明,90\n".as_bytes());
    let report = analyze(&bom);
    assert_eq!(report.encoding, "utf-8-bom");
    assert!(!report.has_risk(), "{:?}", report.findings);

    let no_bom = analyze("姓名,分数\n小明,90\n".as_bytes());
    assert_eq!(no_bom.encoding, "utf-8");
    assert!(kinds("姓名,分数\n小明,90\n".as_bytes()).contains(&"utf8-without-bom".to_string()));
}

#[test]
fn gbk_bytes_detected_as_gb18030() {
    // 姓名,电话,这是简体中文测试,国时为来对开 in GBK
    let bytes: &[u8] = &[
        208, 213, 195, 251, 44, 181, 231, 187, 176, 44, 213, 226, 202, 199, 188, 242, 204, 229,
        214, 208, 206, 196, 178, 226, 202, 212, 44, 185, 250, 202, 177, 206, 170, 192, 180, 182,
        212, 191, 170, 10,
    ];
    let report = analyze(bytes);
    assert_eq!(report.encoding, "gb18030");
    assert!(report.text.contains("这是简体中文测试"));
    assert!(report.has_risk());
}

#[test]
fn big5_bytes_detected_as_big5() {
    // 姓名,電話,這是繁體中文測試,國時為來對開 in Big5
    let bytes: &[u8] = &[
        169, 109, 166, 87, 44, 185, 113, 184, 220, 44, 179, 111, 172, 79, 193, 99, 197, 233, 164,
        164, 164, 229, 180, 250, 184, 213, 44, 176, 234, 174, 201, 172, 176, 168, 211, 185, 239,
        182, 125, 10,
    ];
    let report = analyze(bytes);
    assert_eq!(report.encoding, "big5", "text: {}", report.text);
    assert!(report.text.contains("繁體"));
}

#[test]
fn long_number_flagged_and_masked() {
    let report = analyze(b"id,phone\n1,138001380001234\n");
    let f = report
        .findings
        .iter()
        .find(|f| f.kind == "long-number")
        .expect("long number finding");
    assert_eq!((f.row, f.col), (Some(2), Some(2)));
    assert_eq!(f.masked.as_deref(), Some("138***34"));
    // The full value must never appear in the JSON report.
    let json = report_json(&report, "x.csv");
    assert!(!json.contains("138001380001234"), "{json}");
}

#[test]
fn leading_zero_and_scientific_notation_flagged() {
    let ks = kinds(b"code,card\n00123,1.3800138E+16\n");
    assert!(ks.contains(&"leading-zero".to_string()), "{ks:?}");
    assert!(
        ks.contains(&"scientific-notation-damaged".to_string()),
        "{ks:?}"
    );
    // 0.5 is a normal decimal, not a leading-zero problem.
    assert!(!kinds(b"a\n0.5\n").contains(&"leading-zero".to_string()));
}

#[test]
fn formula_injection_variants() {
    let csv = "a,b,c,d,e,f\n=cmd|' /C calc'!A0,+2+2,-2+3,@SUM(A1:A9),-42,hello\n";
    let report = analyze(csv.as_bytes());
    let hits: Vec<usize> = report
        .findings
        .iter()
        .filter(|f| f.kind == "formula-injection")
        .filter_map(|f| f.col)
        .collect();
    assert_eq!(hits, vec![1, 2, 3, 4], "{:?}", report.findings);
}

#[test]
fn protected_and_apostrophe_cells_are_clean() {
    // What fix writes must re-check clean.
    let csv = "a,b\n\"=\"\"00123\"\"\",'=not-a-formula\n";
    let report = analyze(csv.as_bytes());
    assert!(!report.has_risk(), "{:?}", report.findings);
    // Exactly one string literal is safe, including escaped quotes.
    for cell in ["=\"00123\"", "=\"a\"\"b\"", "=\"\"", "=\"a\"\"\""] {
        let csv = format!("a\n{cell}\n");
        let report = analyze(csv.as_bytes());
        assert!(!report.has_risk(), "{cell}: {:?}", report.findings);
    }
}

#[test]
fn quoted_string_concatenation_is_formula_injection() {
    // Regression: ="x"&SUM(1+2)&"y" starts with =" and ends with ",
    // but Excel evaluates the concatenation -- it is not text protection.
    for cell in [
        "=\"x\"&SUM(1+2)&\"y\"",
        "=\"x\" & \"y\"",
        " =\"x\"&SUM(1+2)&\"y\"",
        "\t=\"x\"&SUM(1+2)&\"y\"",
        "=\"x\"\"&SUM(1+2)",
        "=\"x\";SUM(1+2)",
        "+\"x\"&SUM(1+2)",
        "-\"x\"&SUM(1+2)",
    ] {
        let csv = format!("a,b\n{cell},ok\n");
        let ks = kinds(csv.as_bytes());
        assert!(
            ks.contains(&"formula-injection".to_string()),
            "{cell:?} must be flagged, got {ks:?}"
        );
    }
    // And fix neutralises the bypass instead of passing it through.
    let outcome = fix(b"a\n=\"x\"&SUM(1+2)&\"y\"\n");
    assert_eq!(outcome.changes.len(), 1);
    assert_eq!(outcome.changes[0].action, "prefix-apostrophe");
    // The neutralised output re-checks clean.
    let again = analyze(&outcome.output);
    assert!(!again.has_risk(), "{:?}", again.findings);
    assert_eq!(again.records[1][0], "'=\"x\"&SUM(1+2)&\"y\"");
}

#[test]
fn country_code_phone_and_long_decimal_flagged_not_formula() {
    // `+86...` (13 digits) used to slip through clean even though the
    // README promised country-code numbers are protected, and the
    // grouped form was misreported as formula injection.
    for cell in [
        "+8613800138000",
        "+86 138 0013 8000",
        "+44 (20) 7123-4567",
        "138001380001234.0",
        "1234567890123456.78",
    ] {
        let ks = kinds(format!("a\n{cell}\n").as_bytes());
        assert!(
            ks.iter().any(|k| k.starts_with("long-number")),
            "{cell}: {ks:?}"
        );
        assert!(
            !ks.contains(&"formula-injection".to_string()),
            "{cell}: {ks:?}"
        );
    }
    // fix protects them as text and the result re-checks clean.
    let outcome = fix(b"a,b\n+8613800138000,138001380001234.0\n");
    assert_eq!(outcome.changes.len(), 2, "{:?}", outcome.changes);
    let again = analyze(&outcome.output);
    assert!(!again.has_risk(), "{:?}", again.findings);
    // Short decimals and grouped short numbers stay clean.
    assert!(!analyze(b"a\n1234.56\n").has_risk());
    assert!(!analyze(b"a\n+86 1380013\n").has_risk());
    // A `+` cell that is not phone-shaped is still formula injection.
    assert!(kinds(b"a\n+86+SUM(A1)\n").contains(&"formula-injection".to_string()));
}

#[test]
fn negative_long_number_flagged_not_formula() {
    // Excel coerces `-1234567890123456` to a float and drops precision
    // exactly like the positive form; it used to slip through clean
    // because the digit check rejected the leading `-`.
    for cell in ["-1234567890123456", "-1234567890123.45"] {
        let ks = kinds(format!("a\n{cell}\n").as_bytes());
        assert!(ks.contains(&"long-number".to_string()), "{cell}: {ks:?}");
        assert!(
            !ks.contains(&"formula-injection".to_string()),
            "{cell}: {ks:?}"
        );
    }
    // fix protects them as text (sign kept inside the literal) and
    // the result re-checks clean; the full value is never echoed.
    let outcome = fix(b"a,b\n-1234567890123456,-1234567890123.45\n");
    assert_eq!(outcome.changes.len(), 2, "{:?}", outcome.changes);
    let again = analyze(&outcome.output);
    assert!(!again.has_risk(), "{:?}", again.findings);
    assert_eq!(again.records[1][0], "=\"-1234567890123456\"");
    for f in &outcome.report.findings {
        let masked = f.masked.as_deref().unwrap_or("");
        assert!(!masked.contains("1234567890123456"), "{masked}");
    }
    // Short signed numbers stay clean data.
    assert!(!analyze(b"a\n-42\n").has_risk());
    assert!(!analyze(b"a\n-1234.56\n").has_risk());
}

#[test]
fn ordinary_scientific_notation_is_not_damage() {
    // Small / negative exponents are notation the user wrote on
    // purpose, not a long number Excel already destroyed.
    for cell in ["1e5", "3.2E4", "1.2E-5", "6.02e2"] {
        let report = analyze(format!("a\n{cell}\n").as_bytes());
        assert!(!report.has_risk(), "{cell}: {:?}", report.findings);
    }
    // Large positive exponents still mean lost trailing digits.
    for cell in ["1.38E+16", "9.99E+11", "1E+12"] {
        let ks = kinds(format!("a\n{cell}\n").as_bytes());
        assert!(
            ks.contains(&"scientific-notation-damaged".to_string()),
            "{cell}: {ks:?}"
        );
    }
}

#[test]
fn newline_prefixed_formula_flagged() {
    // `\r=SUM(...)` was already caught; `\n=SUM(...)` was not.
    let ks = kinds(b"a,b\n\"\n=SUM(A1)\",x\n");
    assert!(ks.contains(&"formula-injection".to_string()), "{ks:?}");
}

#[test]
fn date_shape_risks() {
    let ks = kinds("a,b,c,d\n1/2,2-Mar,SEPT2,2024/1/2\n".as_bytes());
    assert!(ks.contains(&"date-shape-ambiguous".to_string()), "{ks:?}");
    assert!(ks.contains(&"date-shape-month-name".to_string()), "{ks:?}");
    assert!(ks.contains(&"date-shape-gene".to_string()), "{ks:?}");
    // ISO-like is info only and does not fail the check by itself.
    let report = analyze(b"a\n2024/1/2\n");
    assert!(!report.has_risk(), "{:?}", report.findings);
}

#[test]
fn delimiter_and_ragged_and_mojibake() {
    let tsv = analyze("姓名\t分数\n小明\t90\n".as_bytes());
    assert_eq!(tsv.delimiter, '\t');
    let semi = analyze(b"a;b\n1;2\n");
    assert_eq!(semi.delimiter, ';');

    assert!(kinds(b"a,b,c\n1,2\n").contains(&"ragged-row".to_string()));
    assert!(kinds("a\n锟斤拷\n".as_bytes()).contains(&"mojibake-suspected".to_string()));
    assert!(kinds(b"").contains(&"empty-file".to_string()));
}

#[test]
fn quoted_fields_with_commas_and_newlines() {
    let report = analyze(b"a,b\n\"hello, world\",\"line1\nline2\"\n");
    assert_eq!(report.rows, 2);
    assert_eq!(report.records[1][0], "hello, world");
    assert_eq!(report.records[1][1], "line1\nline2");
    assert!(!report.has_risk(), "{:?}", report.findings);
}

#[test]
fn fix_protects_and_roundtrips_clean() {
    let input = "姓名,电话,编号,备注\n小明,138001380001234,00123,=SUM(A1:A9)\n";
    let outcome = fix(input.as_bytes());
    assert!(outcome.output.starts_with(&[0xEF, 0xBB, 0xBF]), "BOM");
    let text = String::from_utf8(outcome.output.clone()).unwrap();
    assert!(text.contains("\"=\"\"138001380001234\"\"\""), "{text}");
    assert!(text.contains("\"=\"\"00123\"\"\""), "{text}");
    assert!(text.contains("'=SUM(A1:A9)"), "{text}");
    assert_eq!(outcome.changes.len(), 3);
    assert!(outcome.unfixable.is_empty());
    // Re-checking the fixed file is clean.
    let again = analyze(&outcome.output);
    assert!(!again.has_risk(), "{:?}", again.findings);
}

#[test]
fn fix_transcodes_gbk_to_utf8_bom() {
    let bytes: &[u8] = &[208, 213, 195, 251, 44, 181, 231, 187, 176, 10]; // 姓名,电话
    let outcome = fix(bytes);
    let text = String::from_utf8(outcome.output).unwrap();
    assert!(text.starts_with('\u{feff}'));
    assert!(text.contains("姓名,电话"), "{text}");
    assert_eq!(outcome.report.encoding, "gb18030");
}

#[test]
fn fix_reports_unfixable_scientific_notation() {
    let outcome = fix(b"card\n1.38E+16\n");
    assert_eq!(outcome.unfixable.len(), 1);
    assert_eq!(outcome.unfixable[0].kind, "scientific-notation-damaged");
    // The damaged value is passed through, never "repaired" by invention.
    let text = String::from_utf8(outcome.output).unwrap();
    assert!(text.contains("1.38E+16"), "{text}");
}

#[test]
fn mask_never_reveals_full_value() {
    assert_eq!(mask("138001380001234"), "138***34");
    assert_eq!(mask("00123"), "0***");
    assert_eq!(mask(""), "***");
}

#[test]
fn json_parser_and_base64() {
    let v = json::parse(r#"{"a":[1,"x\n",true,null],"b":{"c":"中文"}}"#).unwrap();
    assert_eq!(v.get("b").unwrap().get("c").unwrap().as_str(), Some("中文"));
    assert!(json::parse("{oops").is_none());
    assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
    assert_eq!(base64_decode("TWE=").unwrap(), b"Ma");
    assert_eq!(base64_decode("TQ==").unwrap(), b"M");
    assert!(base64_decode("!!!").is_none());
}

// --- binary-level tests -----------------------------------------------------

fn run_bin(args: &[&str], stdin_data: Option<&[u8]>) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mojivet"));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn mojivet");
    if let Some(data) = stdin_data {
        let _ = child.stdin.take().unwrap().write_all(data);
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn cli_exit_codes_and_stdin() {
    let (code, out, _) = run_bin(&["--version"], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("mojivet "), "{out}");

    let (code, out, _) = run_bin(&["check", "-", "--json"], Some(b"a,b\n1,2\n"));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("\"verdict\":\"clean\""), "{out}");

    let (code, out, _) = run_bin(&["check", "-", "--json"], Some(b"a\n=SUM(A1)\n"));
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("formula-injection"), "{out}");

    let (code, _, _) = run_bin(&["check", "/nonexistent/nope.csv"], None);
    assert_eq!(code, 2);
    let (code, _, _) = run_bin(&["bogus"], None);
    assert_eq!(code, 2);
    let (code, _, _) = run_bin(&["fix", "-"], Some(b"a\n1\n"));
    assert_eq!(code, 2, "fix without --out is a usage error");
}

#[test]
fn cli_mcp_stdio_check_csv() {
    let requests = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"check_csv\",\"arguments\":{\"content\":\"a\\n138001380001234\\n\"}}}\n",
    );
    let (code, out, _) = run_bin(&["mcp"], Some(requests.as_bytes()));
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "notification gets no reply: {out}");
    assert!(lines[0].contains("\"serverInfo\""), "{}", lines[0]);
    assert!(lines[1].contains("check_csv"), "{}", lines[1]);
    assert!(lines[2].contains("long-number"), "{}", lines[2]);
    assert!(
        !lines[2].contains("138001380001234"),
        "masked: {}",
        lines[2]
    );
}

#[test]
fn fix_refuses_empty_and_ragged() {
    // Regression: fix used to write a BOM-only / ragged file and exit 0.
    for (input, kind) in [
        (&b""[..], "empty-file"),
        (&b"   \n\t\n"[..], "empty-file"),
        (&[0xEF, 0xBB, 0xBF][..], "empty-file"),
        (&b"a,b,c\n1,2\n"[..], "ragged-row"),
        (&b"a,b\n1,2,3\n"[..], "ragged-row"),
        (&b"a,b\n1,2\n3\n"[..], "ragged-row"),
    ] {
        let outcome = fix(input);
        assert!(
            outcome.blocked.iter().any(|f| f.kind == kind),
            "{input:?}: blocked={:?}",
            outcome.blocked
        );
        assert!(outcome.output.is_empty(), "no misleading bytes: {input:?}");
        assert!(outcome.changes.is_empty());
    }
    // Header-only and well-formed inputs are not blocked.
    assert!(fix(b"a,b\n").blocked.is_empty());
    assert!(fix(b"a,b\n1,2\n").blocked.is_empty());
}

#[test]
fn cli_fix_empty_and_ragged_exit_2_and_write_nothing() {
    let dir = std::env::temp_dir().join(format!("mojivet-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let empty = dir.join("empty.csv");
    let ragged = dir.join("ragged.csv");
    let out = dir.join("out.csv");
    std::fs::write(&empty, b"").unwrap();
    std::fs::write(&ragged, b"a,b,c\n1,2\n").unwrap();
    let _ = std::fs::remove_file(&out);

    for input in [&empty, &ragged] {
        let (code, stdout, stderr) = run_bin(
            &[
                "fix",
                input.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--lang",
                "zh",
            ],
            None,
        );
        assert_eq!(code, 2, "stdout={stdout} stderr={stderr}");
        assert!(!out.exists(), "fix must not create --out for {input:?}");
        assert!(stderr.contains("未写入"), "{stderr}");
    }

    // A pre-existing --out is left byte-for-byte untouched, not truncated.
    std::fs::write(&out, b"previous").unwrap();
    let (code, _, _) = run_bin(
        &[
            "fix",
            ragged.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(code, 2);
    assert_eq!(std::fs::read(&out).unwrap(), b"previous");

    // JSON mode reports blocked + written:false, still exit 2, no file.
    let _ = std::fs::remove_file(&out);
    let (code, stdout, _) = run_bin(
        &[
            "fix",
            empty.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--json",
        ],
        None,
    );
    assert_eq!(code, 2, "{stdout}");
    assert!(stdout.contains("\"written\":false"), "{stdout}");
    assert!(stdout.contains("\"blocked\""), "{stdout}");
    assert!(stdout.contains("empty-file"), "{stdout}");
    assert!(!out.exists());

    // --out - emits no CSV on stdout for blocked input.
    let (code, stdout, stderr) = run_bin(&["fix", "-", "--out", "-"], Some(b"a,b,c\n1,2\n"));
    assert_eq!(code, 2, "stdout={stdout} stderr={stderr}");
    assert!(stdout.is_empty(), "stdout must stay empty: {stdout:?}");

    // The ="..." concatenation bypass is caught by check (exit 1).
    let (code, stdout, _) = run_bin(
        &["check", "-", "--json"],
        Some(b"a,b\n=\"x\"&SUM(1+2)&\"y\",ok\n"),
    );
    assert_eq!(code, 1, "{stdout}");
    assert!(stdout.contains("formula-injection"), "{stdout}");

    let _ = std::fs::remove_dir_all(&dir);
}

fn run_bin_env(
    args: &[&str],
    stdin_data: Option<&[u8]>,
    env: &[(&str, Option<&str>)],
) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mojivet"));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Start from a clean locale so the host environment cannot leak in.
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        cmd.env_remove(name);
    }
    for (name, value) in env {
        match value {
            Some(v) => cmd.env(name, v),
            None => cmd.env_remove(name),
        };
    }
    let mut child = cmd.spawn().expect("spawn mojivet");
    if let Some(data) = stdin_data {
        let _ = child.stdin.take().unwrap().write_all(data);
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

#[test]
fn cli_lang_zh_help_report_and_errors() {
    // --lang anywhere, including before/after --help.
    for args in [
        vec!["--lang", "zh", "--help"],
        vec!["--help", "--lang=zh"],
        vec!["check", "--help", "--lang", "zh"],
    ] {
        let (code, out, _) = run_bin_env(&args, None, &[]);
        assert_eq!(code, 0, "{args:?}");
        assert!(out.contains("用法"), "{args:?}: {out}");
        assert!(out.contains("退出码"), "{args:?}: {out}");
    }
    // Chinese human report: labels, severity, place, message, verdict.
    let csv = "姓名,身份证号,备注\n小明,110101199003071234,=SUM(A1:A9)\n";
    let (code, out, _) = run_bin_env(&["check", "-", "--lang", "zh"], Some(csv.as_bytes()), &[]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("文件："), "{out}");
    assert!(out.contains("编码："), "{out}");
    assert!(out.contains("[警告] long-number 第2行第2列"), "{out}");
    assert!(out.contains("12 位以上长数字"), "{out}");
    assert!(out.contains("[严重] formula-injection"), "{out}");
    assert!(out.contains("结果：发现风险"), "{out}");
    assert!(!out.contains("110101199003071234"), "masked: {out}");

    // Clean verdict in Chinese.
    let (code, out, _) = run_bin_env(&["check", "-", "--lang", "zh"], Some(b"a,b\n1,2\n"), &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("通过（未发现风险）"), "{out}");

    // Errors in Chinese.
    let (code, _, err) = run_bin_env(&["bogus", "--lang", "zh"], None, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("未知命令"), "{err}");
    let (code, _, err) = run_bin_env(
        &["check", "/nonexistent/nope.csv", "--lang", "zh"],
        None,
        &[],
    );
    assert_eq!(code, 2);
    assert!(err.contains("无法读取"), "{err}");
    let (code, _, err) = run_bin_env(&["fix", "-", "--lang", "zh"], Some(b"a\n1\n"), &[]);
    assert_eq!(code, 2);
    assert!(err.contains("不原地覆盖"), "{err}");
    // Malformed --lang is a usage error, in the locale language.
    let (code, _, err) = run_bin_env(
        &["--help", "--lang", "fr"],
        None,
        &[("LANG", Some("zh_CN.UTF-8"))],
    );
    assert_eq!(code, 2);
    assert!(err.contains("--lang 只接受 zh 或 en"), "{err}");
}

#[test]
fn cli_lang_en_does_not_regress() {
    let (code, out, _) = run_bin_env(&["--lang", "en", "--help"], None, &[]);
    assert_eq!(code, 0);
    assert!(out.contains("USAGE:"), "{out}");
    assert!(out.contains("EXIT CODES:"), "{out}");
    assert!(
        !has_cjk(&out),
        "English help must not contain Chinese: {out}"
    );

    let csv = "name,id,note\nx,110101199003071234,=SUM(A1:A9)\n";
    let (code, out, _) = run_bin_env(&["check", "-", "--lang", "en"], Some(csv.as_bytes()), &[]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("File: <stdin>"), "{out}");
    assert!(out.contains("[warning] long-number row 2, col 2"), "{out}");
    assert!(out.contains("Verdict: risks-found"), "{out}");
    assert!(!has_cjk(&out), "English report: {out}");

    let (code, _, err) = run_bin_env(&["bogus", "--lang", "en"], None, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown command"), "{err}");
    assert!(!has_cjk(&err), "{err}");
}

#[test]
fn cli_locale_following_and_precedence() {
    // No --lang: LANG=zh_* gives Chinese help.
    let (_, out, _) = run_bin_env(&["--help"], None, &[("LANG", Some("zh_CN.UTF-8"))]);
    assert!(out.contains("用法"), "{out}");
    // LC_ALL beats LANG in both directions.
    let (_, out, _) = run_bin_env(
        &["--help"],
        None,
        &[
            ("LC_ALL", Some("en_US.UTF-8")),
            ("LANG", Some("zh_CN.UTF-8")),
        ],
    );
    assert!(out.contains("USAGE:"), "{out}");
    let (_, out, _) = run_bin_env(
        &["--help"],
        None,
        &[
            ("LC_ALL", Some("zh_CN.UTF-8")),
            ("LANG", Some("en_US.UTF-8")),
        ],
    );
    assert!(out.contains("用法"), "{out}");
    // LC_MESSAGES beats LANG; empty LC_ALL falls through.
    let (_, out, _) = run_bin_env(
        &["--help"],
        None,
        &[
            ("LC_ALL", Some("")),
            ("LC_MESSAGES", Some("en_US.UTF-8")),
            ("LANG", Some("zh_CN.UTF-8")),
        ],
    );
    assert!(out.contains("USAGE:"), "{out}");
    // No locale at all: English.
    let (_, out, _) = run_bin_env(&["--help"], None, &[]);
    assert!(out.contains("USAGE:"), "{out}");
    // Explicit --lang beats a Chinese locale.
    let (_, out, _) = run_bin_env(
        &["--help", "--lang", "en"],
        None,
        &[("LANG", Some("zh_CN.UTF-8"))],
    );
    assert!(out.contains("USAGE:"), "{out}");
    // Locale-driven report language too.
    let (code, out, _) = run_bin_env(
        &["check", "-"],
        Some("a\n00123\n".as_bytes()),
        &[("LANG", Some("zh_CN.UTF-8"))],
    );
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("前导零"), "{out}");
}

#[test]
fn cli_json_keys_stay_english_in_both_languages() {
    let csv = "a,b\n110101199003071234,=SUM(A1)\n";
    for lang in ["zh", "en"] {
        let (code, out, _) = run_bin_env(
            &["check", "-", "--json", "--lang", lang],
            Some(csv.as_bytes()),
            &[],
        );
        assert_eq!(code, 1, "{lang}: {out}");
        for key in [
            "\"tool\":\"mojivet\"",
            "\"file\":",
            "\"encoding\":",
            "\"encoding_confidence\":",
            "\"delimiter\":",
            "\"rows\":",
            "\"cols\":",
            "\"verdict\":\"risks-found\"",
            "\"findings\":",
            "\"kind\":\"long-number\"",
            "\"severity\":\"warn\"",
            "\"row\":2",
            "\"col\":1",
            "\"masked\":",
            "\"message\":",
        ] {
            assert!(out.contains(key), "{lang} missing {key}: {out}");
        }
        assert!(!has_cjk(&out), "{lang} JSON stays English: {out}");
        assert!(json::parse(&out).is_some(), "{lang}: {out}");
    }
    // fix --json keys too, including the refused (blocked) shape.
    let (code, out, _) = run_bin_env(
        &["fix", "-", "--out", "-", "--json", "--lang", "zh"],
        Some(b"a,b,c\n1,2\n"),
        &[],
    );
    assert_eq!(code, 2, "{out}");
    // Blocked report goes to stderr in --out - mode; stdout stays empty.
    assert!(out.is_empty(), "{out}");
}

#[test]
fn cli_fix_human_report_bilingual_and_refusal() {
    let dir = std::env::temp_dir().join(format!("mojivet-lang-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.csv");
    let out_path = dir.join("out.csv");
    std::fs::write(&input, "a,b\n00123,=SUM(A1)\n").unwrap();

    let (code, out, _) = run_bin_env(
        &[
            "fix",
            input.to_str().unwrap(),
            "--out",
            out_path.to_str().unwrap(),
            "--lang",
            "zh",
        ],
        None,
        &[],
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("已写入"), "{out}");
    assert!(out.contains("文本保护"), "{out}");
    assert!(out.contains("中和公式注入"), "{out}");

    let (code, out, _) = run_bin_env(
        &[
            "fix",
            input.to_str().unwrap(),
            "--out",
            out_path.to_str().unwrap(),
            "--lang",
            "en",
        ],
        None,
        &[],
    );
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Wrote "), "{out}");
    assert!(!has_cjk(&out), "{out}");

    // Refusal (ragged) in English: exit 2, nothing written.
    std::fs::write(&input, b"a,b,c\n1,2\n").unwrap();
    let _ = std::fs::remove_file(&out_path);
    let (code, stdout, stderr) = run_bin_env(
        &[
            "fix",
            input.to_str().unwrap(),
            "--out",
            out_path.to_str().unwrap(),
            "--lang",
            "en",
        ],
        None,
        &[],
    );
    assert_eq!(code, 2, "stdout={stdout} stderr={stderr}");
    assert!(stderr.contains("nothing was written"), "{stderr}");
    assert!(!out_path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_mcp_tool_description_follows_lang() {
    let requests = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n";
    let (code, out, _) = run_bin_env(&["mcp", "--lang", "zh"], Some(requests.as_bytes()), &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("体检 CSV"), "{out}");
    assert!(json::parse(out.trim()).is_some(), "valid JSON-RPC: {out}");
    let (code, out, _) = run_bin_env(&["mcp", "--lang", "en"], Some(requests.as_bytes()), &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Check a CSV file"), "{out}");
    assert!(json::parse(out.trim()).is_some(), "valid JSON-RPC: {out}");
}
