#!/usr/bin/env python3
"""生成 GBK 编码的示例 CSV（examples/gbk.csv）。

仓库里同时附了生成好的 gbk.csv 二进制样例；这个脚本说明它是怎么来的，
也可以重新生成一份逐字节相同的：

    python3 examples/make-gbk-example.py

样例内容是虚构的：姓名/电话/身份证号均为编造，不对应任何真实个人。
"""
from pathlib import Path

ROWS = [
    "姓名,手机号,身份证号,城市",
    "小明,13800138000,110101199003071234,北京",
    "小红,13912345678,110101199505124567,上海",
    "小刚,8613800138000,110101198812120987,广州",
]


def main() -> None:
    text = "\r\n".join(ROWS) + "\r\n"
    out = Path(__file__).with_name("gbk.csv")
    out.write_bytes(text.encode("gbk"))
    print(f"wrote {out} ({out.stat().st_size} bytes, GBK)")


if __name__ == "__main__":
    main()
