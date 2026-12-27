# Changelog

All notable changes to mojivet are documented here.
本项目的所有重要变更都记录在这里。

## [Unreleased]

## [0.1.1] - 2026-12-28

### Fixed

- 长数字覆盖补全：`+8613800138000`、`+86 138 0013 8000` 这类带国家码
  手机号此前漏报（分组写法还被误报为公式注入），长小数
  `138001380001234.0` / `1234567890123456.78` 此前也漏报；现在都按
  `long-number` 检出并由 `fix` 做文本保护。
- 科学计数误报修复：`1e5`、`3.2E4`、`1.2E-5` 等普通科学计数不再被
  报成已损坏（此前还会让 `fix` 列为不可修复）；只有 `1.38E+16` 这类
  大正指数才报 `scientific-notation-damaged`。
- 公式注入审计补上换行前缀：`"\n=SUM(A1)"` 与 `"\r=SUM(A1)"` 一样检出。
  演示页的检查逻辑同步更新。

## [0.1.0] - 2026-12-28

首个版本。First release.

### Added

- `mojivet check <file|-> [--json]`：编码检测（UTF-8 / UTF-8 BOM / ASCII /
  UTF-16LE/BE / GB18030(GBK 家族）与 Big5 启发式区分，带置信度）、分隔符
  检测（逗号/Tab/分号/竖线）、乱码迹象、长数字（≥12 位，含分组写法）、
  前导零、科学计数已损坏警告、公式注入（`= + - @` 开头）、日期形状风险、
  列数不一致、引号未闭合、空文件。报告只给行列号与类型，长数字打码。
- `mojivet fix <file|-> --out <file|-> [--json]`：输出 UTF-8 BOM 逗号 CSV；
  长数字/前导零/日期形状用 `="..."` 文本保护，公式注入加 `'` 前缀；
  逐格变更报告；不原地覆盖源文件；已丢精度如实列入 `unfixable`。
- `mojivet mcp`：MCP stdio server，工具 `check_csv`
  （`path` / `content` / `content_base64` 三选一）。
- 退出码：0 干净、1 有风险（或 fix 后仍有不可修复项）、2 用法/IO 错误
  或 fix 拒写空文件/列数不一致输入（不创建/不覆盖 --out，JSON
  `"written":false` + `blocked`，不假成功）。
- 公式注入审计：只有恰好是一个 `="..."` 字符串字面量才算已保护，
  `="x"&SUM(1+2)&"y"` 等拼接绕过照样检出。
- 示例（干净/GBK/长数字/公式注入/日期形状/已损坏，GBK 附生成脚本）、
  单文件中文演示页、agent SKILL.md、中英 README。
- 唯一依赖 `encoding_rs`（GB18030/Big5 解码表），其余仅用标准库手写。
