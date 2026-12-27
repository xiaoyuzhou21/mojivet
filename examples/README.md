# mojivet 示例 / Examples

所有示例数据均为虚构（姓名、手机号、身份证号都是编造的）。
All sample data is invented.

| 文件 | 内容 | `mojivet check` 预期 |
| --- | --- | --- |
| `clean.csv` | UTF-8 BOM、普通数据 | 退出码 0，`clean` |
| `gbk.csv` | GBK 编码 + 18 位身份证号（`make-gbk-example.py` 生成，二进制样例） | 退出码 1，`non-utf8-encoding` + `long-number` |
| `long-number.csv` | UTF-8 无 BOM、18 位身份证号、13 位带国家码手机号、前导零工号 | 退出码 1 |
| `formula-injection.csv` | `=` `+` `-` `@` 开头的公式注入单元格（`-42` 是正常负数，不报） | 退出码 1 |
| `date-risk.csv` | `SEPT2`、`1/2`、`2-Mar` 等会被 Excel 转成日期的文本 | 退出码 1 |
| `damaged.csv` | 已变成科学计数的银行卡号，精度已丢 | 退出码 1，`scientific-notation-damaged`，`fix` 也无法恢复 |

重新生成 GBK 样例：

```sh
python3 examples/make-gbk-example.py
```

试一下修复（不会原地覆盖源文件）：

```sh
mojivet fix examples/gbk.csv --out /tmp/gbk-fixed.csv --json
mojivet check /tmp/gbk-fixed.csv   # 退出码 0
```
