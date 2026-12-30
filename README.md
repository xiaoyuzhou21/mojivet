**🌐 语言 / Language：[简体中文](README.zh-CN.md) · English** · CLI 中文界面：`mojivet --lang zh --help`（默认跟随 locale）

# mojivet

> 🧭 **One entry point**: this tool is now collected under
> [guardvet 守验](https://github.com/xiaoyuzhou21/guardvet) (one binary + one MCP server +
> one routing Skill, with the full tool index and install guide) — run it there
> as `guardvet check csv <file>`.
> This repo stays and remains usable; maintenance is now a slower weekly pass —
> bug fixes and real-world reports still welcome. Main line:
> [pipefit](https://github.com/xiaoyuzhou21/pipefit) · Featured:
> [unpackvet](https://github.com/xiaoyuzhou21/unpackvet).

**Vet your Chinese CSV before Excel gets to it — mojibake, long numbers, and formula injection, checked and fixed.**

[![CI](https://img.shields.io/github/actions/workflow/status/xiaoyuzhou21/mojivet/ci.yml?branch=main&label=CI)](https://github.com/xiaoyuzhou21/mojivet/actions)
[![Release](https://img.shields.io/github/v/release/xiaoyuzhou21/mojivet)](https://github.com/xiaoyuzhou21/mojivet/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**~586 KiB · Rust CLI + MCP stdio · JSON + exit codes for agents/CI · reports carry row, column, type and a masked preview only — full long numbers are never echoed.**

Install: download a [release binary](https://github.com/xiaoyuzhou21/mojivet/releases) (Linux/macOS/Windows), or build from source:

```sh
git clone https://github.com/xiaoyuzhou21/mojivet && cd mojivet && cargo build --release
```

The three classic Chinese-CSV accidents, checked in one pass and fixed where fixable:

1. **Mojibake** — a GBK file opened as UTF-8, or UTF-8 without BOM guessed wrong by Windows Excel.
2. **Long-number damage** — 18-digit ID / bank-card numbers truncated to Excel's 15 significant digits (tail becomes zeros, shown as scientific notation); leading-zero codes like `00123` become `123`.
3. **Formula injection** — cells starting with `=`, `+`, `-`, `@` that Excel runs as formulas (CSV injection).

```console
$ mojivet check examples/gbk.csv
$ mojivet fix examples/gbk.csv --out gbk-fixed.csv --json
$ mojivet check gbk-fixed.csv   # exit code 0
```

## Desktop app (no command line, direct install)

Drag a CSV in to check GBK mojibake, long-number damage and formula injection; one click saves a fixed copy next to the original. Original untouched, no upload.

**[⬇️ Download the desktop app (app-v0.1.3)](https://github.com/xiaoyuzhou21/mojivet/releases/tag/app-v0.1.3)**: macOS `.dmg` / Windows `setup.exe` / Linux `.deb` (plus a portable AppImage) — double-click to install, no tar.gz unpacking. Unsigned build (no certificate bought): macOS right-click → Open on first launch; Windows SmartScreen → More info → Run anyway. Intel Mac not covered yet. See [app/README.md](app/README.md) (Chinese).

## Install (one line / let your AI do it / manual)

macOS / Linux, one line (detects OS/arch, verifies SHA256, installs to `~/.local/bin`, no sudo):

```sh
curl -fsSL https://raw.githubusercontent.com/xiaoyuzhou21/mojivet/main/install.sh | sh
```

Windows PowerShell:

```powershell
irm https://raw.githubusercontent.com/xiaoyuzhou21/mojivet/main/install.ps1 | iex
```

> Wary of `curl | sh`? Fair. The script is short — read [install.sh](install.sh) first, or grab the package for your OS from [Releases](https://github.com/xiaoyuzhou21/mojivet/releases) and check it against `SHA256SUMS.txt`. Verify with `mojivet --version`.

**Let your AI install it** — paste this one sentence to your AI agent:

> Please install mojivet for me: download the build for my OS from the latest Release at https://github.com/xiaoyuzhou21/mojivet, verify its SHA256, put it on my PATH, run `mojivet --version` to verify, then tell me how to use it (in one line: rescue mojibake CSVs and protect long numbers: `mojivet --help`).

With a Rust toolchain, install from [crates.io](https://crates.io/crates/mojivet): `cargo install mojivet`

## Commands

```sh
mojivet check <file|-> [--json] [--lang zh|en]   # inspect; - reads stdin
mojivet fix <file|-> --out <file|-> [--json] [--lang zh|en]
mojivet mcp [--lang zh|en]                       # MCP stdio server, tool: check_csv
mojivet --help | --version [--lang zh|en]
```

`fix` writes UTF-8 BOM + comma-delimited + CRLF CSV (opens cleanly in Excel), and:

- protects long numbers (≥12 digits), leading zeros and date-shaped text as `="..."` so Excel shows them verbatim;
- neutralises formula-injection cells with a leading `'`;
- reports every changed cell (`--json` for machine-readable output);
- **never overwrites the input in place** (`--out` equal to the input is an error, exit 2);
- **refuses empty or ragged input** (rows whose field count differs from the header): exit 2, `--out` is neither created nor overwritten, JSON reports `"written":false` with a `blocked` list — no misleading "fixed" file, no false success;
- cannot recover precision that is already gone: scientific-notation values and mojibake already baked into the text are listed under `unfixable`, never invented.

## Language

The interface is bilingual: `--lang zh|en` wins wherever it appears
(including `--help` and errors); without it the locale decides
(`LC_ALL` > `LC_MESSAGES` > `LANG`, first non-empty value containing
`zh` means Chinese, otherwise English). Help, the human report and
errors follow the selected language; JSON field names and `message`
values always stay English for stable machine consumption. The demo
page defaults to Chinese with an English toggle.

## Checks

Encoding detection (UTF-8 / UTF-8 BOM / ASCII / UTF-16LE/BE by BOM, GB18030 (GBK family) vs Big5 heuristically with an `encoding_confidence` of high/medium/low), delimiter detection (comma/tab/semicolon/pipe), mojibake signs already in the text, `long-number` (≥12 digits, incl. grouped forms, `+86…` country-code phone numbers, long decimals like `138001380001234.0`, and negative long numbers like `-1234567890123456`), `leading-zero`, `scientific-notation-damaged` (only large positive exponents like `1.38E+16`; ordinary `1e5` / `1.2E-5` is not flagged), `formula-injection` (`=` `+` `-` `@` after optional leading spaces/tabs; plain signed numbers like `-42` are fine; only a cell that is exactly one `="..."` string literal counts as protected — concatenation like `="x"&SUM(1+2)&"y"` is flagged), `date-shape-*` (`1/2`, `2-Mar`, `SEPT2`, `3月5日`; ISO-like `2024/1/2` is info only), `ragged-row`, `unterminated-quote`, `empty-file`. Quoted fields with embedded commas/newlines are parsed properly.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | `check` clean; or `fix` written with nothing unfixable |
| `1` | `check` found risks (info-level findings don't count); or `fix` written but unfixable items remain |
| `2` | Usage or I/O error; or `fix` refused empty/ragged input (nothing written) |

## MCP / AI agents

`mojivet mcp` serves one tool, `check_csv`, over stdio JSON-RPC. Pass exactly one of `path`, `content` (UTF-8 text), or `content_base64` (raw bytes — use this for GBK/Big5 files). It returns the same JSON report as `check --json`. There is also an agent [SKILL.md](skills/mojivet/SKILL.md).

## Privacy

Reports contain row, column, type and a masked preview (e.g. `110***34`) only — **full long numbers are never echoed**. `check` is read-only, there are no network requests, and no cell formula is ever executed. All sample data is invented.

## Limitations, stated plainly

- GBK vs Big5 separation is heuristic; short files that decode cleanly both ways get `low` confidence and can be mislabelled. Check `encoding_confidence` before trusting a transcode.
- Already-damaged values stay damaged: scientific-notation tails and text already turned into mojibake cannot be recovered from the file.
- An 11-digit phone number fits Excel's 15 significant digits and is not flagged; with country code `86` (13 digits, with or without the leading `+`, grouped or not) it is protected.
- Formula injection covers the `=` `+` `-` `@` prefixes only (OWASP's `|` and `%` are out of scope); the `'` prefix `fix` adds may be visible in some non-Excel tools.
- `fix` normalises the delimiter to comma; date-shape protection (`="1/2"`) is Excel-oriented.
- Not an antivirus; it checks only the CSV risks listed above.

## Dependency

Exactly one: [`encoding_rs`](https://crates.io/crates/encoding_rs) for the WHATWG GB18030 / Big5 decoder tables (too large to hand-roll correctly). CSV parsing, JSON, MCP and the CLI are hand-written on std only.

## Examples and demo

- [`examples/`](examples/) — clean, GBK (with generator script), long-number, formula-injection, date-risk and already-damaged samples.
- [`demo/index.html`](demo/index.html) — single-file drag-and-drop demo page (Chinese by default, English toggle): drop a CSV and it is checked locally in the browser — no upload, no network requests (simplified checks; the CLI is authoritative).

## Related projects

More small Rust tools by the same author, all MIT with Chinese/English READMEs:

- [pipefit](https://github.com/xiaoyuzhou21/pipefit) — is your CLI agent-friendly? 16 checks, 100 points.
- [enclofit](https://github.com/xiaoyuzhou21/enclofit) — parametric electronics enclosure generator: JSON in, STL out.
- [unpackvet](https://github.com/xiaoyuzhou21/unpackvet) — vet ZIP/TAR archives before extracting.
- [sendvet](https://github.com/xiaoyuzhou21/sendvet) — check what is hiding inside Office files before you send them.
- [allowvet](https://github.com/xiaoyuzhou21/allowvet) — cross-agent allowlist audit for Claude Code / Codex / Cursor.
- [svgvet](https://github.com/xiaoyuzhou21/svgvet) — audit SVGs before embedding them.

## License

MIT, Copyright Alejandro. See [LICENSE](LICENSE) and [SECURITY.md](SECURITY.md).

## MCP Registry

- MCP Registry name: `mcp-name: io.github.xiaoyuzhou21/mojivet`
- 作为 MCP 服务器运行 / Run as an MCP server (stdio): `mojivet mcp`
