/*
 * 本文件原为 Termux terminal-emulator（Apache-2.0，上游 v0.119.0-beta.3）的衍生文件；
 * 2026-12-17（P2）已改写为证道自研 Rust 终端仿真核心（rust/term）的只读行快照：
 * 文本/样式/链接区间由 Rust 按需灌入，本类只保留渲染与链接扫描需要的读取方法与 findAllStartOfColumn。
 * 修改点汇总见仓库根目录 PROVENANCE.md §3。This file has been modified by the zhengdao project.
 */

package com.termux.terminal;

import com.example.zhengdao.terminal.ZdTermNative;

/**
 * 一行的只读快照（由 {@link TerminalBuffer#getRowSnapshot(int)} 创建）。
 * 字段布局保持与旧实现兼容：`mText` 是 UTF-16 字符序列（宽字符占两列，组合字符紧跟基字符），
 * `mStyle` 按显示列索引。
 */
public final class TerminalRow {

    /** 行文本（UTF-16；长度 = getSpaceUsed()）。 */
    public char[] mText;
    private int mSpaceUsed;
    private long[] mStyle;
    private int[] mLinkStarts;
    private int[] mLinkEnds;
    private String[] mLinkUris;
    private int mLinkCount;

    TerminalRow(
        char[] text,
        long[] style,
        int[] linkStarts,
        int[] linkEnds,
        String[] linkUris,
        int linkCount) {
        this.mText = text;
        this.mSpaceUsed = text.length;
        this.mStyle = style;
        this.mLinkStarts = linkStarts;
        this.mLinkEnds = linkEnds;
        this.mLinkUris = linkUris;
        this.mLinkCount = linkCount;
    }

    static TerminalRow fromNative(TerminalEmulator emulator, int externalRow) {
        long handle = emulator.getNativeHandle();
        String text = ZdTermNative.nativeGetRowText(handle, externalRow);
        char[] chars = text == null ? new char[0] : text.toCharArray();
        long[] styles = ZdTermNative.nativeGetRowStyles(handle, externalRow);
        if (styles == null) styles = new long[Math.max(0, emulator.mColumns)];

        int[] starts = null;
        int[] ends = null;
        String[] uris = null;
        int count = 0;
        String encoded = ZdTermNative.nativeGetRowLinks(handle, externalRow);
        if (encoded != null && !encoded.isEmpty()) {
            String[] records = encoded.split("\n");
            starts = new int[records.length];
            ends = new int[records.length];
            uris = new String[records.length];
            for (String record : records) {
                if (record.isEmpty()) continue;
                String[] parts = record.split("\t", 3);
                if (parts.length != 3) continue;
                try {
                    starts[count] = Integer.parseInt(parts[0]);
                    ends[count] = Integer.parseInt(parts[1]);
                    uris[count] = parts[2];
                    count++;
                } catch (NumberFormatException ignored) {
                    // 忽略畸形记录（不应出现）
                }
            }
        }
        return new TerminalRow(chars, styles, starts, ends, uris, count);
    }

    public int getSpaceUsed() {
        return mSpaceUsed;
    }

    public long getStyle(int column) {
        return mStyle[column];
    }

    /** 某列是否落在 OSC 8 链接区间内；命中返回 URI，否则 null。 */
    public String getLinkAt(int column) {
        if (mLinkCount == 0 || column < 0 || column >= mStyle.length) return null;
        for (int i = 0; i < mLinkCount; i++) {
            if (column >= mLinkStarts[i] && column < mLinkEnds[i]) return mLinkUris[i];
        }
        return null;
    }

    public boolean hasLinks() {
        return mLinkCount > 0;
    }

    /**
     * 列 → 字符索引（与旧 TerminalRow.findStartOfColumn 同判据）：
     * 列号 >= 列数时返回行尾（证道 🟡9 修复）。
     */
    public int findStartOfColumn(int column) {
        final int columns = mStyle.length;
        if (column >= columns) return mSpaceUsed;

        int currentColumn = 0;
        int currentCharIndex = 0;
        while (true) {
            int newCharIndex = currentCharIndex;
            char c = mText[newCharIndex++];
            boolean isHigh = Character.isHighSurrogate(c);
            int codePoint = isHigh ? Character.toCodePoint(c, mText[newCharIndex++]) : c;
            int wcwidth = WcWidth.width(codePoint);
            if (wcwidth > 0) {
                currentColumn += wcwidth;
                if (currentColumn == column) {
                    while (newCharIndex < mSpaceUsed) {
                        if (Character.isHighSurrogate(mText[newCharIndex])) {
                            if (WcWidth.width(Character.toCodePoint(mText[newCharIndex], mText[newCharIndex + 1])) <= 0) {
                                newCharIndex += 2;
                            } else {
                                break;
                            }
                        } else if (WcWidth.width(mText[newCharIndex]) <= 0) {
                            newCharIndex++;
                        } else {
                            break;
                        }
                    }
                    return newCharIndex;
                } else if (currentColumn > column) {
                    return currentCharIndex;
                }
            }
            currentCharIndex = newCharIndex;
        }
    }
}
