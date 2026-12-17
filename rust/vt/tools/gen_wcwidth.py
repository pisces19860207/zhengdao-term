#!/usr/bin/env python3
"""从 Unicode 字符数据库（Python 标准库 unicodedata）生成终端显示宽度区间表。

用法：
    python rust/vt/tools/gen_wcwidth.py > rust/vt/src/wcwidth_tables.rs

数据来源：Unicode Character Database（Unicode, Inc.，Unicode Data Files 许可），
经 Python 标准库 `unicodedata.east_asian_width` / `unicodedata.category` 读取。
本脚本不读取任何终端实现源码。

规则（每个码点返回 0 / 1 / 2）：
- C0 / DEL / C1 控制字符：0（与渲染层约定一致：控制字符不占列）；
- 组合字符（Mn / Me）、格式字符（Cf，U+00AD 软连字符除外）：0；
- 谚文中声/终声字母 U+1160..U+11FF：0；
- East_Asian_Width 为 W 或 F：2；
- 其余：1。
"""

import unicodedata as ud


def is_zero_width(cp: int) -> bool:
    if cp == 0x00AD:  # soft hyphen：按可见宽度 1 处理
        return False
    if 0x1160 <= cp <= 0x11FF:  # Hangul Jamo medial vowels / final consonants
        return True
    cat = ud.category(chr(cp))
    return cat in ("Mn", "Me", "Cf")


def is_wide(cp: int) -> bool:
    return ud.east_asian_width(chr(cp)) in ("W", "F")


def to_ranges(pred) -> list[tuple[int, int]]:
    ranges: list[tuple[int, int]] = []
    start = None
    for cp in range(0x110000):
        if 0xD800 <= cp <= 0xDFFF:
            ok = False
        else:
            ok = pred(cp)
        if ok and start is None:
            start = cp
        elif not ok and start is not None:
            ranges.append((start, cp - 1))
            start = None
    if start is not None:
        ranges.append((start, 0x10FFFF))
    return ranges


def emit(name: str, ranges: list[tuple[int, int]]) -> str:
    lines = [f"const {name}: &[(u32, u32)] = &["]
    row = "    "
    for lo, hi in ranges:
        item = f"(0x{lo:X}, 0x{hi:X}), "
        if len(row) + len(item) > 100:
            lines.append(row.rstrip())
            row = "    "
        row += item
    if row.strip():
        lines.append(row.rstrip())
    lines.append("];")
    return "\n".join(lines)


def main() -> None:
    zero = to_ranges(is_zero_width)
    wide = to_ranges(is_wide)
    print("// 本文件由 rust/vt/tools/gen_wcwidth.py 自动生成，请勿手改。")
    print(f"// 数据来源：Unicode Character Database {ud.unidata_version}（Unicode, Inc.）。")
    print("// 许可见 https://www.unicode.org/license.txt（Unicode Data Files 许可）。")
    print()
    print(emit("ZERO_WIDTH_RANGES", zero))
    print()
    print(emit("WIDE_RANGES", wide))


if __name__ == "__main__":
    main()