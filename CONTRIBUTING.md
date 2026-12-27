# Contributing

感谢参与 mojivet。Thanks for helping with mojivet.

## 开发 / Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
./target/release/mojivet check examples/gbk.csv --json; echo "exit=$?"
```

## 约定 / Ground rules

- **报告绝不回显完整长数字**：新检查项只能输出行、列、类型和打码预览。
  Never echo a full long number in any report, error, or log.
- **不编造修复**：已丢精度（科学计数、已烘进文本的乱码）只能报告为
  不可修复。Never invent digits to "repair" damaged values.
- **依赖保持克制**：目前唯一依赖是 `encoding_rs`（GB18030/Big5 解码表）。
  新增依赖请先开 issue 说明为什么标准库做不到。
- **示例数据必须虚构**：姓名、手机号、身份证号、银行卡号一律编造，
  不要提交任何真实个人数据。All sample data must be invented.
- **文档与源码一致**：改了行为就同步改 README（中英）、SKILL.md、
  CHANGELOG；不宣称做不到的事（如恢复已丢精度）。
- 新检查项请带测试：`tests/cli.rs` 里加用例，覆盖检出与不误报两面
  （例如 `-42` 不是公式注入、`0.5` 不是前导零问题）。

## 提 issue / PR

- Bug 请附最小合成复现文件（虚构数据）、命令与退出码。
- 安全问题走私密报告，见 [SECURITY.md](SECURITY.md)，不要开公开 issue。
