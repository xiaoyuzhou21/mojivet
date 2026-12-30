**🌐 语言 / Language：简体中文 · [English](README.md)** · CLI 英文界面：`mojivet --lang en --help`（默认跟随 locale）

# mojivet

> 🧭 **统一入口**：这个小工具现在收在 [guardvet 守验](https://github.com/xiaoyuzhou21/guardvet) 一个入口里
> （一个二进制 + 一个 MCP 服务器 + 一个路由 Skill，全部工具清单与安装方法都在里面），
> 在那边用 `guardvet check csv <文件>` 调用。
> 本仓保留、照常可用，维护降频为周巡检，修 bug 和真实反馈照样欢迎。
> 主线在 [pipefit](https://github.com/xiaoyuzhou21/pipefit)，主推 [unpackvet](https://github.com/xiaoyuzhou21/unpackvet)。

**中文 CSV 先过一遍，再交给 Excel——别让乱码、长数字和公式注入先下手。**

[![CI](https://img.shields.io/github/actions/workflow/status/xiaoyuzhou21/mojivet/ci.yml?branch=main&label=CI)](https://github.com/xiaoyuzhou21/mojivet/actions)
[![Release](https://img.shields.io/github/v/release/xiaoyuzhou21/mojivet)](https://github.com/xiaoyuzhou21/mojivet/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**约 586 KiB · Rust CLI + MCP stdio · JSON + 退出码供 agent/CI 做门禁 · 报告只给行列号与类型，长数字打码，绝不回显完整值。**

安装：下载 [Release 二进制](https://github.com/xiaoyuzhou21/mojivet/releases)（Linux/macOS/Windows），或从源码构建：

```sh
git clone https://github.com/xiaoyuzhou21/mojivet && cd mojivet && cargo build --release
```

三件最常见的中文 CSV 事故，`mojivet` 一次查清、能修的直接修：

1. **乱码**：GBK 文件被按 UTF-8 打开、UTF-8 无 BOM 被 Windows Excel 猜错编码，满屏 `锟斤拷`。
2. **长数字损坏**：18 位身份证号、银行卡号被 Excel 截成 15 位有效数字，后几位变 0，还显示成科学计数；前导零工号 `00123` 变 `123`。
3. **公式注入**：`=SUM(...)`、`+2+2`、`@SUM(...)` 这类单元格在 Excel 里会被当公式执行（CSV injection）。

```console
$ mojivet check examples/gbk.csv --lang zh
文件：examples/gbk.csv
编码：gb18030（置信度：低）  分隔符：逗号（','）  行×列：4×4
[警告] non-utf8-encoding 全文件: 检测为 gb18030（置信度低，启发式判断）：按 UTF-8 打开的工具会看到乱码
[警告] long-number 第2行第3列 [110***34]: 12 位以上长数字：Excel 只保留 15 位有效数字，还可能显示成科学计数
...
结果：发现风险（修复建议：跑 mojivet fix）

$ mojivet fix examples/gbk.csv --out gbk-fixed.csv --json
{"tool":"mojivet",...,"encoding_from":"gb18030","encoding_to":"utf-8-bom",...,
 "changes":[{"row":2,"col":3,"kind":"long-number","action":"protect-as-text"},...],
 "unfixable":[]}

$ mojivet check gbk-fixed.csv   # 退出码 0
```

## 桌面 App（不用命令行，直接安装）

把 CSV 拖进窗口，体检 GBK 乱码、长数字防损坏、公式注入；一键生成修复版另存为新文件，原文件不动、不上传。

**[⬇️ 下载桌面 App（app-v0.1.3）](https://github.com/xiaoyuzhou21/mojivet/releases/tag/app-v0.1.3)**：macOS `.dmg` / Windows `setup.exe` / Linux `.deb`（另有免安装 AppImage），双击安装即可，不用解压 tar.gz。未签名（没买证书）：macOS 首次右键点 App → 打开；Windows 点「更多信息 → 仍要运行」。Intel Mac 暂未覆盖。说明见 [app/README.md](app/README.md)。

## 安装（一键 / 让 AI 装 / 手动）

macOS / Linux 一行搞定（自动识别系统、校验 SHA256、装到 `~/.local/bin`，不用 sudo）：

```sh
curl -fsSL https://raw.githubusercontent.com/xiaoyuzhou21/mojivet/main/install.sh | sh
```

Windows PowerShell：

```powershell
irm https://raw.githubusercontent.com/xiaoyuzhou21/mojivet/main/install.ps1 | iex
```

> 不放心 `curl | sh` 很正常：脚本很短，先打开 [install.sh](install.sh) 看完再跑，或者到 [Releases](https://github.com/xiaoyuzhou21/mojivet/releases) 手动下载对应系统的包并核对 `SHA256SUMS.txt`。装好后运行 `mojivet --version` 验证。

**让 AI 帮你装**——把这一句话复制给你的 AI agent：

> 请帮我安装 mojivet：从 https://github.com/xiaoyuzhou21/mojivet 的最新 Release 下载适合我系统的版本，校验 SHA256，装到 PATH 并运行 `mojivet --version` 验证，装好告诉我怎么用（一句话：救乱码 CSV、保护长数字：`mojivet --help`）。

有 Rust 工具链也可以从 [crates.io](https://crates.io/crates/mojivet) 装：`cargo install mojivet`

## 命令

```sh
mojivet check <file|-> [--json] [--lang zh|en]   # 体检；- 表示 stdin
mojivet fix <file|-> --out <file|-> [--json] [--lang zh|en]
mojivet mcp [--lang zh|en]                       # MCP stdio 服务，工具 check_csv
mojivet --help | --version [--lang zh|en]
```

`fix` 输出 UTF-8 BOM + 逗号分隔 + CRLF 的 CSV（Excel 打开不乱码），并且：

- 长数字（≥12 位）、前导零、日期形状文本用 `="..."` 文本保护，Excel 原样显示；
- 公式注入单元格加 `'` 前缀中和；
- 逐格变更报告（`--json` 时为 JSON，含行、列、类型、动作）；
- **不原地覆盖源文件**：`--out` 与输入相同会直接报错（退出码 2）；
- **空文件/列数不一致（ragged）直接拒写**：退出码 2，`--out` 不创建也不覆盖，JSON 报告 `"written":false` 并列出 `blocked`——不产出误导文件、不假成功；
- 已经丢掉的精度修不回来：科学计数（如 `6.220202E+18`）和已烘进文本的乱码只会如实列入 `unfixable`，绝不编造数字。

## 语言

界面中英双语：`--lang zh|en` 显式优先（可放在任意位置，含 `--help`
与报错）；未指定时跟随系统 locale（`LC_ALL > LC_MESSAGES > LANG`，
首个非空值含 `zh` 为中文，否则英文）。`--help`、人类报告、错误信息
与 MCP 工具说明都随语言切换；JSON 字段名与 `message` 值始终为英文
不变，方便机读。演示页中文默认，可切换 English。

## 检查项目

| 类型 kind | 含义 |
| --- | --- |
| `non-utf8-encoding` | 检测为 GB18030（GBK 家族）/ Big5 / UTF-16；GBK 与 Big5 的区分是启发式，报告带 `encoding_confidence`（high/medium/low） |
| `utf8-without-bom` | UTF-8 无 BOM，Windows Excel 可能猜错编码 |
| `mojibake-suspected` | 文本里已有乱码迹象（`�`、`锟斤拷`、UTF-8 被按 Latin-1 解的痕迹、私用区字符、控制字符） |
| `long-number` / `long-number-grouped` | ≥12 位纯数字、空格/连字符分组的长数字（如银行卡号分组写法）、`+86…` 带国家码手机号、长小数（如 `138001380001234.0`）、负长数字（如 `-1234567890123456`，Excel 同样截精度） |
| `leading-zero` | `00123` 这类前导零，Excel 打开会丢零（`0.5` 不报） |
| `scientific-notation-damaged` | `1.38E+16` 这类大指数科学计数，尾数精度大概率已丢，**不可恢复**（`1e5`、`1.2E-5` 等普通科学计数不报） |
| `formula-injection` | 去掉前导空格/Tab 后以 `=`、`+`、`-`、`@` 开头且不是普通带符号数字（`-42` 不报）；只有恰好是一个 `="..."` 字符串字面量的单元格才算已保护，`="x"&SUM(1+2)&"y"` 这类拼接照样报 |
| `date-shape-*` | `1/2`、`2-Mar`、`SEPT2`、`3月5日` 等会被 Excel 静默转成日期的文本；`2024/1/2` 只记 info |
| `ragged-row` / `unterminated-quote` / `empty-file` | 列数与表头不一致、引号未闭合、空文件 |
| `non-comma-delimiter` | 分隔符是 Tab/分号/竖线（info，不单独判失败） |

分隔符自动检测（逗号/Tab/分号/竖线）；CSV 解析支持引号字段、字段内逗号与换行。

## 退出码

| 退出码 | 含义 |
| --- | --- |
| `0` | `check` 干净；或 `fix` 写入成功且无不可修复项 |
| `1` | `check` 有风险（info 级别不算）；或 `fix` 已写入但仍有不可修复项 |
| `2` | 用法错误、I/O 错误，或 `fix` 拒写空文件/列数不一致输入（未产出文件） |

## MCP / AI agent

```sh
mojivet mcp   # stdio JSON-RPC，提供工具 check_csv
```

`check_csv` 三选一传参：`path`（本机文件路径）、`content`（UTF-8 文本）、`content_base64`（原始字节，GBK/Big5 文件用这个）。返回与 `check --json` 相同的 JSON 报告。仓库里还有给 agent 用的 [SKILL.md](skills/mojivet/SKILL.md)。

## 隐私

报告只包含行、列、类型和打码预览（如 `110***34`），**从不回显完整长数字**。`check` 只读；无网络请求；不执行单元格里的任何公式。示例数据全部虚构。

## 局限（说清楚）

- GBK 与 Big5 区分是启发式：两者都能解码的短文件置信度为 low，结论可能错；`fix` 按检测结果转码前请看一眼 `encoding_confidence`。
- 已损坏的值修不回来：科学计数尾数、已变成 `锟斤拷` 的文本，丢失的信息不在文件里了。
- 11 位手机号本身在 Excel 的 15 位有效数字内，不报；带国家码 `86` 变 13 位后会被保护（带不带 `+`、分不分组都算）。
- 公式注入只覆盖 `=` `+` `-` `@` 四种开头（OWASP 的 `|`、`%` 开头不在范围内）；`fix` 的 `'` 前缀在部分非 Excel 工具里会显示出来。
- `fix` 把分隔符统一成逗号；日期形状保护（`="1/2"`）同理只对 Excel 语义友好。
- 不是杀毒软件，不判断文件“是否有毒”，只查上面列出的 CSV 风险。

## 依赖

只有一个依赖：[`encoding_rs`](https://crates.io/crates/encoding_rs)，提供 WHATWG 标准的 GB18030 / Big5 解码表（手写码表既大又容易错）。其余 CSV 解析、JSON、MCP、CLI 全部手写、仅用标准库。

## 示例与演示

- [`examples/`](examples/)：干净、GBK、长数字、公式注入、日期形状、已损坏各一份，GBK 样例附生成脚本。
- [`demo/index.html`](demo/index.html)：单文件拖放演示页（中文默认、可切换 English）：把 CSV 拖进去即在浏览器本地检查，不上传、无网络请求（简化版检查，结论以 CLI 为准）。

## 同系列项目

同一作者的其他 Rust 小工具，均为 MIT、中英双语 README：

- [pipefit](https://github.com/xiaoyuzhou21/pipefit) — 你的 CLI 对 Agent 友好吗？16 项检查 100 分。
- [enclofit](https://github.com/xiaoyuzhou21/enclofit) — 参数化电子外壳生成器：JSON 进，STL 出。
- [unpackvet](https://github.com/xiaoyuzhou21/unpackvet) — 解压前先体检 ZIP/TAR。
- [sendvet](https://github.com/xiaoyuzhou21/sendvet) — 发送 Office 文件前先查里面藏着什么。
- [allowvet](https://github.com/xiaoyuzhou21/allowvet) — 跨 agent 放行规则审计（Claude Code / Codex / Cursor）。
- [svgvet](https://github.com/xiaoyuzhou21/svgvet) — SVG 嵌入前先审计。

## 许可证

MIT，Copyright Alejandro。见 [LICENSE](LICENSE)。安全问题见 [SECURITY.md](SECURITY.md)。
