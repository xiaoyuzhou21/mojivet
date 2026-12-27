//! mojivet CLI: `check`, `fix`, `mcp`.
//! Exit codes: 0 clean / written, 1 risks found (or unfixable remain
//! after `fix`), 2 usage or I/O error.
//!
//! Interface language: `--lang zh|en` anywhere in argv wins; otherwise
//! the locale decides (LC_ALL > LC_MESSAGES > LANG, containing `zh`
//! means Chinese). JSON field names and messages stay English.

use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use mojivet::i18n::{self, Lang};
use mojivet::json::{self, Value};
use mojivet::{analyze, base64_decode, fix, fix_json, json_escape, report_json, Finding, Report};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP_ZH: &str = "\
mojivet — 中文 CSV 体检：乱码修复 + 长数字防损坏 + 公式注入审计

用法：
    mojivet check <文件|-> [--json] [--lang zh|en]
    mojivet fix <文件|-> --out <文件|-> [--json] [--lang zh|en]
    mojivet mcp [--lang zh|en]
    mojivet --help | --version [--lang zh|en]

语言：
    --lang zh|en 显式优先（可放在任意位置，含 --help 与报错）；
    未指定时跟随系统 locale（LC_ALL > LC_MESSAGES > LANG，
    首个非空值含 zh 为中文，否则英文）。JSON 字段名始终为英文不变。

check   体检：检测编码 (UTF-8/BOM/GB18030/Big5 启发式)、分隔符、乱码迹象、
        长数字 (>=12 位 / 前导零 / 科学计数已损坏警告)、公式注入单元格
        (= + - @ 开头)、日期形状风险。报告只给行列号与类型，长数字打码；
        修复建议就是跑 fix（能修的直接修，修不了的如实报告）。
fix     输出 UTF-8 BOM CSV：长数字/前导零/日期形状用 =\"...\" 文本保护，
        公式注入加 ' 前缀，逐格变更报告 (--json 为 JSON)。
        已丢精度（科学计数、已烘进文本的乱码）无法恢复，只会如实报告。
        空文件/列数不一致 (ragged) 直接拒写：退出码 2，不创建/不覆盖 --out。
mcp     MCP stdio 服务 (JSON-RPC)，提供工具 check_csv。

退出码：
    0  通过（未发现风险）/ fix 写入成功且无不可修复项
    1  发现风险（警告/严重）；fix 时表示已写入但仍有不可修复项
    2  用法错误、I/O 错误，或 fix 拒写（空文件/列数不一致，未产出文件）
";

const HELP_EN: &str = "\
mojivet — vet Chinese CSV before Excel: mojibake fix + long-number
protection + formula-injection audit

USAGE:
    mojivet check <file|-> [--json] [--lang zh|en]
    mojivet fix <file|-> --out <file|-> [--json] [--lang zh|en]
    mojivet mcp [--lang zh|en]
    mojivet --help | --version [--lang zh|en]

LANGUAGE:
    --lang zh|en wins (anywhere in the arguments, including --help
    and errors); without it the locale decides (LC_ALL > LC_MESSAGES
    > LANG, first non-empty value containing zh means Chinese,
    otherwise English). JSON field names always stay English.

check   Inspect encoding (UTF-8/BOM/GB18030/Big5 heuristic), delimiter,
        mojibake signs, long numbers (>=12 digits / leading zeros /
        scientific-notation damage), formula-injection cells
        (starting with = + - @) and date-shape risks. The report gives
        row, column and type only; long numbers are masked. The fix
        suggestion is to run fix (it repairs what it can and reports
        the rest honestly).
fix     Write UTF-8 BOM CSV: long numbers / leading zeros / date shapes
        are protected as =\"...\" text, formula injection gets a '
        prefix, and every changed cell is reported (--json for JSON).
        Precision already lost (scientific notation, baked-in
        mojibake) cannot be recovered and is reported as unfixable.
        Empty or ragged input is refused: exit 2, --out is neither
        created nor overwritten.
mcp     MCP stdio server (JSON-RPC) with one tool: check_csv.

EXIT CODES:
    0  clean (no risks found) / fix written, nothing unfixable
    1  risks found (warning/high); for fix: written, unfixable remain
    2  usage or I/O error, or fix refused empty/ragged input
       (no file produced)
";

fn help(lang: Lang) -> &'static str {
    lang.t(HELP_EN, HELP_ZH)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("mojivet: {message}");
            ExitCode::from(2)
        }
    }
}

/// Pull `--lang zh|en` / `--lang=zh|en` out of argv wherever it appears
/// (last one wins), so help, reports and errors all agree. The value of
/// `--out` is never mistaken for a flag. `Err(())` = malformed `--lang`.
fn extract_lang(args: &[String]) -> Result<(Lang, Vec<String>), ()> {
    let mut explicit: Option<Lang> = None;
    let mut rest: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--out" {
            rest.push(arg.clone());
            if let Some(value) = args.get(i + 1) {
                rest.push(value.clone());
                i += 1;
            }
        } else if arg == "--lang" {
            i += 1;
            explicit = Some(args.get(i).and_then(|v| Lang::parse(v)).ok_or(())?);
        } else if let Some(value) = arg.strip_prefix("--lang=") {
            explicit = Some(Lang::parse(value).ok_or(())?);
        } else {
            rest.push(arg.clone());
        }
        i += 1;
    }
    Ok((explicit.unwrap_or_else(Lang::from_env), rest))
}

fn run(args: &[String]) -> Result<u8, String> {
    let (lang, args) = match extract_lang(args) {
        Ok(pair) => pair,
        Err(()) => {
            let lang = Lang::from_env();
            return Err(format!(
                "{}\n\n{}",
                lang.t(
                    "--lang expects zh or en (e.g. --lang zh)",
                    "--lang 只接受 zh 或 en（例如 --lang zh）"
                ),
                help(lang)
            ));
        }
    };
    let Some(first) = args.first() else {
        print!("{}", help(lang));
        return Ok(2);
    };
    match first.as_str() {
        "--help" | "-h" | "help" => {
            print!("{}", help(lang));
            Ok(0)
        }
        "--version" | "-V" | "version" => {
            println!("mojivet {VERSION}");
            Ok(0)
        }
        "check" => cmd_check(&args[1..], lang),
        "fix" => cmd_fix(&args[1..], lang),
        "mcp" => {
            if args.len() > 1 {
                Err(format!(
                    "{}\n\n{}",
                    lang.t("mcp takes no extra arguments", "mcp 不接受额外参数"),
                    help(lang)
                ))
            } else {
                cmd_mcp(lang)
            }
        }
        other => Err(format!(
            "{}: {other}\n\n{}",
            lang.t("unknown command", "未知命令"),
            help(lang)
        )),
    }
}

fn read_input(path: &str, lang: Lang) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut buf = Vec::new();
        io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| format!("{}: {e}", lang.t("cannot read stdin", "读取 stdin 失败")))?;
        Ok(buf)
    } else {
        std::fs::read(path)
            .map_err(|e| format!("{} {path}: {e}", lang.t("cannot read", "无法读取")))
    }
}

fn label(path: &str) -> &str {
    if path == "-" {
        "<stdin>"
    } else {
        path
    }
}

fn place(f: &Finding, lang: Lang) -> String {
    match (f.row, f.col, lang) {
        (Some(r), Some(c), Lang::Zh) => format!("第{r}行第{c}列"),
        (Some(r), None, Lang::Zh) => format!("第{r}行"),
        (Some(r), Some(c), Lang::En) => format!("row {r}, col {c}"),
        (Some(r), None, Lang::En) => format!("row {r}"),
        (_, _, Lang::Zh) => "全文件".to_string(),
        (_, _, Lang::En) => "whole file".to_string(),
    }
}

fn print_human(report: &Report, file_label: &str, lang: Lang) {
    if lang.is_zh() {
        println!("文件：{file_label}");
        println!(
            "编码：{}（置信度：{}）  分隔符：{}（{:?}）  行×列：{}×{}",
            report.encoding,
            i18n::confidence_label(&report.encoding_confidence, lang),
            i18n::delimiter_label(report.delimiter, lang),
            report.delimiter,
            report.rows,
            report.cols
        );
    } else {
        println!("File: {file_label}");
        println!(
            "Encoding: {} (confidence: {})  Delimiter: {} ({:?})  Rows×cols: {}×{}",
            report.encoding,
            report.encoding_confidence,
            i18n::delimiter_label(report.delimiter, lang),
            report.delimiter,
            report.rows,
            report.cols
        );
    }
    if report.findings.is_empty() {
        println!(
            "{}",
            lang.t(
                "Verdict: clean (no risks found)",
                "结果：通过（未发现风险）"
            )
        );
        return;
    }
    for f in &report.findings {
        let masked = f
            .masked
            .as_ref()
            .map(|m| format!(" [{m}]"))
            .unwrap_or_default();
        println!(
            "[{}] {} {}{}: {}",
            i18n::severity_label(&f.severity, lang),
            f.kind,
            place(f, lang),
            masked,
            i18n::message(&f.kind, &f.message, lang)
        );
    }
    if report.has_risk() {
        println!(
            "{}",
            lang.t(
                "Verdict: risks-found",
                "结果：发现风险（修复建议：跑 mojivet fix）"
            )
        );
    } else {
        println!(
            "{}",
            lang.t(
                "Verdict: clean (info-level notes only)",
                "结果：通过（只有提示级别）"
            )
        );
    }
}

fn cmd_check(args: &[String], lang: Lang) -> Result<u8, String> {
    let mut file: Option<&str> = None;
    let mut json_out = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json_out = true,
            "--help" | "-h" => {
                print!("{}", help(lang));
                return Ok(0);
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("{}: {s}", lang.t("unknown option", "未知选项")));
            }
            s => {
                if file.is_some() {
                    return Err(lang
                        .t("check takes exactly one file", "check 只接受一个文件")
                        .to_string());
                }
                file = Some(s);
            }
        }
    }
    let file = file.ok_or_else(|| {
        lang.t(
            "usage: mojivet check <file|-> [--json] [--lang zh|en]",
            "用法：mojivet check <文件|-> [--json] [--lang zh|en]",
        )
        .to_string()
    })?;
    let bytes = read_input(file, lang)?;
    let report = analyze(&bytes);
    if json_out {
        println!("{}", report_json(&report, label(file)));
    } else {
        print_human(&report, label(file), lang);
    }
    Ok(if report.has_risk() { 1 } else { 0 })
}

fn cmd_fix(args: &[String], lang: Lang) -> Result<u8, String> {
    let mut file: Option<&str> = None;
    let mut out: Option<&str> = None;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--help" | "-h" => {
                print!("{}", help(lang));
                return Ok(0);
            }
            "--out" => {
                i += 1;
                out = Some(
                    args.get(i)
                        .ok_or_else(|| {
                            lang.t("--out needs a file path", "--out 需要一个文件路径")
                                .to_string()
                        })?
                        .as_str(),
                );
            }
            s if s.starts_with("--out=") => out = Some(&s["--out=".len()..]),
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("{}: {s}", lang.t("unknown option", "未知选项")));
            }
            s => {
                if file.is_some() {
                    return Err(lang
                        .t("fix takes exactly one input file", "fix 只接受一个输入文件")
                        .to_string());
                }
                file = Some(s);
            }
        }
        i += 1;
    }
    let file = file.ok_or_else(|| {
        lang.t(
            "usage: mojivet fix <file|-> --out <file|-> [--json] [--lang zh|en]",
            "用法：mojivet fix <文件|-> --out <文件|-> [--json] [--lang zh|en]",
        )
        .to_string()
    })?;
    let out = out.ok_or_else(|| {
        lang.t(
            "fix needs --out <file> (the input is never overwritten in place)",
            "fix 需要 --out <文件>（不原地覆盖源文件）",
        )
        .to_string()
    })?;
    if file != "-" && out != "-" {
        let same = match (std::fs::canonicalize(file), std::fs::canonicalize(out)) {
            (Ok(a), Ok(b)) => a == b,
            _ => Path::new(file) == Path::new(out),
        };
        if same {
            return Err(lang
                .t(
                    "--out must differ from the input file (no in-place overwrite)",
                    "--out 不能与输入文件相同（不原地覆盖）",
                )
                .to_string());
        }
    }
    let bytes = read_input(file, lang)?;
    let outcome = fix(&bytes);
    if !outcome.blocked.is_empty() {
        // Empty / ragged input: refuse rather than write a misleading
        // "fixed" file and report success. Nothing is created or
        // overwritten; stdout stays empty in --out - mode.
        if json_out {
            let out_label = if out == "-" { "<stdout>" } else { out };
            let report = fix_json(&outcome, label(file), out_label);
            if out == "-" {
                eprintln!("{report}");
            } else {
                println!("{report}");
            }
        } else {
            for f in &outcome.blocked {
                eprintln!(
                    "[{}] {} {}: {}",
                    lang.t("refused", "拒写"),
                    f.kind,
                    place(f, lang),
                    i18n::message(&f.kind, &f.message, lang)
                );
            }
            eprintln!(
                "mojivet: {}",
                lang.t(
                    "input is empty or ragged; nothing was written (--out neither created nor overwritten)",
                    "输入为空文件或列数不一致，未写入任何文件（--out 未创建/未覆盖）"
                )
            );
        }
        return Ok(2);
    }
    if out == "-" {
        io::stdout()
            .write_all(&outcome.output)
            .map_err(|e| format!("{}: {e}", lang.t("cannot write stdout", "写入 stdout 失败")))?;
        // Report goes to stderr so stdout stays a clean CSV stream.
        if json_out {
            eprintln!("{}", fix_json(&outcome, label(file), "<stdout>"));
        } else if lang.is_zh() {
            eprintln!(
                "已修复 {} 处，{} 项不可修复（编码 {} -> utf-8-bom）",
                outcome.changes.len(),
                outcome.unfixable.len(),
                outcome.report.encoding
            );
        } else {
            eprintln!(
                "Fixed {} cell(s), {} unfixable (encoding {} -> utf-8-bom)",
                outcome.changes.len(),
                outcome.unfixable.len(),
                outcome.report.encoding
            );
        }
    } else {
        std::fs::write(out, &outcome.output)
            .map_err(|e| format!("{} {out}: {e}", lang.t("cannot write", "无法写入")))?;
        if json_out {
            println!("{}", fix_json(&outcome, label(file), out));
        } else {
            if lang.is_zh() {
                println!(
                    "已写入 {out}：编码 {} -> utf-8-bom，分隔符 -> 逗号，逐格变更 {} 处",
                    outcome.report.encoding,
                    outcome.changes.len()
                );
            } else {
                println!(
                    "Wrote {out}: encoding {} -> utf-8-bom, delimiter -> comma, {} cell change(s)",
                    outcome.report.encoding,
                    outcome.changes.len()
                );
            }
            for c in &outcome.changes {
                if lang.is_zh() {
                    println!(
                        "  第{}行第{}列 {} -> {}",
                        c.row,
                        c.col,
                        c.kind,
                        i18n::action_label(&c.action, lang)
                    );
                } else {
                    println!("  row {}, col {} {} -> {}", c.row, c.col, c.kind, c.action);
                }
            }
            for f in &outcome.unfixable {
                println!(
                    "[{}] {} {}: {}",
                    lang.t("unfixable", "不可修复"),
                    f.kind,
                    place(f, lang),
                    i18n::message(&f.kind, &f.message, lang)
                );
            }
        }
    }
    Ok(if outcome.unfixable.is_empty() { 0 } else { 1 })
}

// ---------------------------------------------------------------------------
// MCP stdio server: newline-delimited JSON-RPC 2.0, one tool: check_csv
// ---------------------------------------------------------------------------

fn check_csv_schema(lang: Lang) -> String {
    let (description, path_desc, content_desc, b64_desc) = if lang.is_zh() {
        (
            "体检 CSV：中文编码乱码风险（UTF-8/BOM/GB18030/Big5 启发式）、分隔符、长数字（>=12 位、前导零、科学计数已损坏）、公式注入单元格（= + - @ 开头）与日期形状风险。返回 JSON 报告，只给行列号、类型与打码预览，绝不回显完整长数字。path、content（UTF-8 文本）、content_base64（原始字节，GBK/Big5 文件用这个）三选一。",
            "本机 .csv 文件路径",
            "CSV 内容（UTF-8 文本）",
            "原始 CSV 字节的 base64（GBK/Big5 文件用这个）",
        )
    } else {
        (
            "Check a CSV file for Chinese-encoding mojibake risk (UTF-8/BOM/GB18030/Big5 heuristic), delimiter, long numbers (>=12 digits, leading zeros, scientific-notation damage), formula-injection cells (= + - @) and date-shape risks. Returns a JSON report with row/col/kind and masked previews only; full long numbers are never echoed. Provide exactly one of: path, content (UTF-8 text), or content_base64 (raw bytes, e.g. a GBK file).",
            "Path to a .csv file on this machine",
            "CSV content as UTF-8 text",
            "Raw CSV bytes, base64-encoded (use for GBK/Big5 files)",
        )
    };
    format!(
        "{{\"name\":\"check_csv\",\"description\":\"{}\",\"inputSchema\":{{\"type\":\"object\",\"properties\":{{\"path\":{{\"type\":\"string\",\"description\":\"{}\"}},\"content\":{{\"type\":\"string\",\"description\":\"{}\"}},\"content_base64\":{{\"type\":\"string\",\"description\":\"{}\"}}}},\"additionalProperties\":false}}}}",
        json_escape(description),
        json_escape(path_desc),
        json_escape(content_desc),
        json_escape(b64_desc)
    )
}

fn rpc_result(id: &Value, result_json: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id.to_json(),
        result_json
    )
}

fn rpc_error(id: &Value, code: i64, message: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":\"{}\"}}}}",
        id.to_json(),
        code,
        json_escape(message)
    )
}

fn tool_check_csv(arguments: &Value, lang: Lang) -> Result<String, String> {
    let (bytes, file_label) = if let Some(path) = arguments.get("path").and_then(Value::as_str) {
        (
            std::fs::read(path)
                .map_err(|e| format!("{} {path}: {e}", lang.t("cannot read", "无法读取")))?,
            path.to_string(),
        )
    } else if let Some(content) = arguments.get("content").and_then(Value::as_str) {
        (content.as_bytes().to_vec(), "<content>".to_string())
    } else if let Some(b64) = arguments.get("content_base64").and_then(Value::as_str) {
        (
            base64_decode(b64).ok_or_else(|| {
                lang.t(
                    "content_base64 is not valid base64",
                    "content_base64 不是合法的 base64",
                )
                .to_string()
            })?,
            "<content_base64>".to_string(),
        )
    } else {
        return Err(lang
            .t(
                "check_csv needs one of: path, content, content_base64",
                "check_csv 需要 path、content、content_base64 三选一",
            )
            .to_string());
    };
    let report = analyze(&bytes);
    Ok(report_json(&report, &file_label))
}

fn handle_rpc(request: &Value, lang: Lang) -> Option<String> {
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let id = request.get("id").cloned();
    // Notifications (no id) get no reply.
    let id = id?;
    Some(match method {
        "initialize" => rpc_result(
            &id,
            &format!(
                "{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"mojivet\",\"version\":\"{VERSION}\"}}}}"
            ),
        ),
        "ping" => rpc_result(&id, "{}"),
        "tools/list" => rpc_result(
            &id,
            &format!("{{\"tools\":[{}]}}", check_csv_schema(lang)),
        ),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if name != "check_csv" {
                rpc_error(
                    &id,
                    -32602,
                    &format!("{}: {name}", lang.t("unknown tool", "未知工具")),
                )
            } else {
                let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
                match tool_check_csv(&arguments, lang) {
                    Ok(report) => rpc_result(
                        &id,
                        &format!(
                            "{{\"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\"isError\":false}}",
                            json_escape(&report)
                        ),
                    ),
                    Err(message) => rpc_result(
                        &id,
                        &format!(
                            "{{\"content\":[{{\"type\":\"text\",\"text\":\"{}\"}}],\"isError\":true}}",
                            json_escape(&message)
                        ),
                    ),
                }
            }
        }
        _ => rpc_error(
            &id,
            -32601,
            &format!("{}: {method}", lang.t("method not found", "未知方法")),
        ),
    })
}

fn cmd_mcp(lang: Lang) -> Result<u8, String> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line =
            line.map_err(|e| format!("{}: {e}", lang.t("cannot read stdin", "读取 stdin 失败")))?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match json::parse(&line) {
            Some(request) => handle_rpc(&request, lang),
            None => Some(rpc_error(
                &Value::Null,
                -32700,
                lang.t("parse error", "JSON 解析错误"),
            )),
        };
        if let Some(response) = response {
            writeln!(stdout, "{response}")
                .and_then(|()| stdout.flush())
                .map_err(|e| {
                    format!("{}: {e}", lang.t("cannot write stdout", "写入 stdout 失败"))
                })?;
        }
    }
    Ok(0)
}
