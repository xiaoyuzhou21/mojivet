//! mojivet CLI: `check`, `fix`, `mcp`.
//! Exit codes: 0 clean / written, 1 risks found (or unfixable remain
//! after `fix`), 2 usage or I/O error.

use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use mojivet::json::{self, Value};
use mojivet::{analyze, base64_decode, fix, fix_json, json_escape, report_json, Report};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP: &str = "\
mojivet — 中文 CSV 乱码修复 + 长数字防损坏 + 公式注入审计
Fix Chinese CSV mojibake, protect long numbers, audit formula injection.

用法 USAGE:
    mojivet check <file|-> [--json]
    mojivet fix <file|-> --out <file|-> [--json]
    mojivet mcp
    mojivet --help | --version

check   检测编码 (UTF-8/BOM/GB18030/Big5 启发式)、分隔符、乱码迹象、
        长数字 (>=12 位 / 前导零 / 科学计数已损坏警告)、公式注入单元格
        (= + - @ 开头)、日期形状风险。只报告行列号与类型，长数字打码。
fix     输出 UTF-8 BOM CSV：长数字/前导零/日期形状用 =\"...\" 文本保护，
        公式注入加 ' 前缀，逐格变更报告 (--json 为 JSON)。
        已丢精度（科学计数、已烘进文本的乱码）无法恢复，只会如实报告。
        空文件/列数不一致 (ragged) 直接拒写：退出码 2，不创建/不覆盖 --out。
mcp     MCP stdio server (JSON-RPC)，提供工具 check_csv。

退出码 EXIT CODES:
    0  干净 / fix 写入成功且无不可修复项
    1  有风险；fix 时表示已写入但仍有不可修复项
    2  用法错误、I/O 错误，或 fix 拒写（空文件/列数不一致，未产出文件）
";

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

fn run(args: &[String]) -> Result<u8, String> {
    let Some(first) = args.first() else {
        print!("{HELP}");
        return Ok(2);
    };
    match first.as_str() {
        "--help" | "-h" | "help" => {
            print!("{HELP}");
            Ok(0)
        }
        "--version" | "-V" | "version" => {
            println!("mojivet {VERSION}");
            Ok(0)
        }
        "check" => cmd_check(&args[1..]),
        "fix" => cmd_fix(&args[1..]),
        "mcp" => cmd_mcp(),
        other => Err(format!("未知命令 unknown command: {other}\n\n{HELP}")),
    }
}

fn read_input(path: &str) -> Result<Vec<u8>, String> {
    if path == "-" {
        let mut buf = Vec::new();
        io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| format!("读取 stdin 失败: {e}"))?;
        Ok(buf)
    } else {
        std::fs::read(path).map_err(|e| format!("无法读取 {path}: {e}"))
    }
}

fn label(path: &str) -> &str {
    if path == "-" {
        "<stdin>"
    } else {
        path
    }
}

fn print_human(report: &Report, file_label: &str) {
    println!("文件 file: {file_label}");
    println!(
        "编码 encoding: {} (confidence: {})  分隔符 delimiter: {:?}  行列 rows×cols: {}×{}",
        report.encoding, report.encoding_confidence, report.delimiter, report.rows, report.cols
    );
    if report.findings.is_empty() {
        println!("结果 verdict: clean（未发现风险）");
        return;
    }
    for f in &report.findings {
        let place = match (f.row, f.col) {
            (Some(r), Some(c)) => format!("第{r}行第{c}列"),
            (Some(r), None) => format!("第{r}行"),
            _ => "全文件".to_string(),
        };
        let masked = f
            .masked
            .as_ref()
            .map(|m| format!(" [{m}]"))
            .unwrap_or_default();
        println!(
            "[{}] {} {}{}: {}",
            f.severity, f.kind, place, masked, f.message
        );
    }
    println!("结果 verdict: {}", report.verdict());
}

fn cmd_check(args: &[String]) -> Result<u8, String> {
    let mut file: Option<&str> = None;
    let mut json_out = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json_out = true,
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(0);
            }
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("未知选项 unknown option: {s}"));
            }
            s => {
                if file.is_some() {
                    return Err("check 只接受一个文件".to_string());
                }
                file = Some(s);
            }
        }
    }
    let file = file.ok_or("用法: mojivet check <file|-> [--json]")?;
    let bytes = read_input(file)?;
    let report = analyze(&bytes);
    if json_out {
        println!("{}", report_json(&report, label(file)));
    } else {
        print_human(&report, label(file));
    }
    Ok(if report.has_risk() { 1 } else { 0 })
}

fn cmd_fix(args: &[String]) -> Result<u8, String> {
    let mut file: Option<&str> = None;
    let mut out: Option<&str> = None;
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(0);
            }
            "--out" => {
                i += 1;
                out = Some(args.get(i).ok_or("--out 需要一个文件路径")?.as_str());
            }
            s if s.starts_with("--out=") => out = Some(&s["--out=".len()..]),
            s if s.starts_with('-') && s != "-" => {
                return Err(format!("未知选项 unknown option: {s}"));
            }
            s => {
                if file.is_some() {
                    return Err("fix 只接受一个输入文件".to_string());
                }
                file = Some(s);
            }
        }
        i += 1;
    }
    let file = file.ok_or("用法: mojivet fix <file|-> --out <file|-> [--json]")?;
    let out = out.ok_or("fix 需要 --out <file>（不原地覆盖源文件）")?;
    if file != "-" && out != "-" {
        let same = match (std::fs::canonicalize(file), std::fs::canonicalize(out)) {
            (Ok(a), Ok(b)) => a == b,
            _ => Path::new(file) == Path::new(out),
        };
        if same {
            return Err("--out 不能与输入文件相同（不原地覆盖）".to_string());
        }
    }
    let bytes = read_input(file)?;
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
                let place = match f.row {
                    Some(r) => format!("第{r}行"),
                    None => "全文件".to_string(),
                };
                eprintln!("[拒写] {} {}: {}", f.kind, place, f.message);
            }
            eprintln!("mojivet: 输入为空文件或列数不一致，未写入任何文件（--out 未创建/未覆盖）");
        }
        return Ok(2);
    }
    if out == "-" {
        io::stdout()
            .write_all(&outcome.output)
            .map_err(|e| format!("写入 stdout 失败: {e}"))?;
        // Report goes to stderr so stdout stays a clean CSV stream.
        if json_out {
            eprintln!("{}", fix_json(&outcome, label(file), "<stdout>"));
        } else {
            eprintln!(
                "已修复 {} 处，{} 项不可修复（编码 {} -> utf-8-bom）",
                outcome.changes.len(),
                outcome.unfixable.len(),
                outcome.report.encoding
            );
        }
    } else {
        std::fs::write(out, &outcome.output).map_err(|e| format!("无法写入 {out}: {e}"))?;
        if json_out {
            println!("{}", fix_json(&outcome, label(file), out));
        } else {
            println!(
                "已写入 {out}：编码 {} -> utf-8-bom，分隔符 -> comma，逐格变更 {} 处",
                outcome.report.encoding,
                outcome.changes.len()
            );
            for c in &outcome.changes {
                println!("  第{}行第{}列 {} -> {}", c.row, c.col, c.kind, c.action);
            }
            for f in &outcome.unfixable {
                let place = match (f.row, f.col) {
                    (Some(r), Some(c)) => format!("第{r}行第{c}列"),
                    _ => "全文件".to_string(),
                };
                println!("[不可修复] {} {}: {}", f.kind, place, f.message);
            }
        }
    }
    Ok(if outcome.unfixable.is_empty() { 0 } else { 1 })
}

// ---------------------------------------------------------------------------
// MCP stdio server: newline-delimited JSON-RPC 2.0, one tool: check_csv
// ---------------------------------------------------------------------------

const CHECK_CSV_SCHEMA: &str = r#"{"name":"check_csv","description":"Check a CSV file for Chinese-encoding mojibake risk (UTF-8/BOM/GB18030/Big5 heuristic), delimiter, long numbers (>=12 digits, leading zeros, scientific-notation damage), formula-injection cells (= + - @) and date-shape risks. Returns a JSON report with row/col/kind and masked previews only; full long numbers are never echoed. Provide exactly one of: path, content (UTF-8 text), or content_base64 (raw bytes, e.g. a GBK file).","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Path to a .csv file on this machine"},"content":{"type":"string","description":"CSV content as UTF-8 text"},"content_base64":{"type":"string","description":"Raw CSV bytes, base64-encoded (use for GBK/Big5 files)"}},"additionalProperties":false}}"#;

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

fn tool_check_csv(arguments: &Value) -> Result<String, String> {
    let (bytes, file_label) = if let Some(path) = arguments.get("path").and_then(Value::as_str) {
        (
            std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?,
            path.to_string(),
        )
    } else if let Some(content) = arguments.get("content").and_then(Value::as_str) {
        (content.as_bytes().to_vec(), "<content>".to_string())
    } else if let Some(b64) = arguments.get("content_base64").and_then(Value::as_str) {
        (
            base64_decode(b64).ok_or("content_base64 is not valid base64")?,
            "<content_base64>".to_string(),
        )
    } else {
        return Err("check_csv needs one of: path, content, content_base64".to_string());
    };
    let report = analyze(&bytes);
    Ok(report_json(&report, &file_label))
}

fn handle_rpc(request: &Value) -> Option<String> {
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
        "tools/list" => rpc_result(&id, &format!("{{\"tools\":[{CHECK_CSV_SCHEMA}]}}")),
        "tools/call" => {
            let params = request.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            if name != "check_csv" {
                rpc_error(&id, -32602, &format!("unknown tool: {name}"))
            } else {
                let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
                match tool_check_csv(&arguments) {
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
        _ => rpc_error(&id, -32601, &format!("method not found: {method}")),
    })
}

fn cmd_mcp() -> Result<u8, String> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.map_err(|e| format!("读取 stdin 失败: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match json::parse(&line) {
            Some(request) => handle_rpc(&request),
            None => Some(rpc_error(&Value::Null, -32700, "parse error")),
        };
        if let Some(response) = response {
            writeln!(stdout, "{response}")
                .and_then(|()| stdout.flush())
                .map_err(|e| format!("写入 stdout 失败: {e}"))?;
        }
    }
    Ok(0)
}
