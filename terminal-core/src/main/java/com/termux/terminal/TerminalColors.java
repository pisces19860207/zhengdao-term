package com.termux.terminal;

import android.graphics.Color;

import com.example.zhengdao.terminal.ZdTermNative;

/**
 * 当前终端颜色（若与默认不同）。P2 起当前调色板状态由 Rust 持有，
 * 本类保存一份镜像数组供渲染层零 JNI 读取；`reset*()` 会把主题默认色表下发回 Rust。
 */
public final class TerminalColors {

    /** 静态默认配色方案（应用主题写入这里）。 */
    public static final TerminalColorScheme COLOR_SCHEME = new TerminalColorScheme();

    /**
     * 当前终端颜色镜像（通常来自配色主题，可被 OSC 4/10/11/12 动态改写，
     * 每次 append/reset 后从 Rust 同步）。
     */
    public final int[] mCurrentColors = new int[TextStyle.NUM_INDEXED_COLORS];

    /** 关联的原生仿真器句柄（0 = 未关联，纯 JVM 用法）。 */
    private long mNativeHandle = 0;

    /** Create a new instance with default colors from the theme. */
    public TerminalColors() {
        reset();
    }

    /** 由 TerminalEmulator 构造后关联原生句柄，并把 Rust 当前色表同步过来。 */
    void attachNative(long handle) {
        mNativeHandle = handle;
        syncFromNative();
    }

    /** 从 Rust 拉取当前调色板到镜像数组。 */
    void syncFromNative() {
        if (mNativeHandle != 0) {
            ZdTermNative.nativeCopyColors(mNativeHandle, mCurrentColors);
        }
    }

    /** Reset a particular indexed color with the default color from the color theme. */
    public void reset(int index) {
        if (index < 0 || index >= TextStyle.NUM_INDEXED_COLORS) return;
        if (mNativeHandle != 0) {
            ZdTermNative.nativeResetColorIndex(mNativeHandle, index);
            syncFromNative();
        } else {
            mCurrentColors[index] = COLOR_SCHEME.mDefaultColors[index];
        }
    }

    /** Reset all indexed colors with the default color from the color theme. */
    public void reset() {
        if (mNativeHandle != 0) {
            ZdTermNative.nativeSetDefaultPalette(mNativeHandle, COLOR_SCHEME.mDefaultColors);
            syncFromNative();
        } else {
            System.arraycopy(COLOR_SCHEME.mDefaultColors, 0, mCurrentColors, 0, TextStyle.NUM_INDEXED_COLORS);
        }
    }

    /**
     * Parse color according to http://manpages.ubuntu.com/manpages/intrepid/man3/XQueryColor.3.html
     * <p/>
     * Highest bit is set if successful, so return value is 0xFF${R}${G}${B}. Return 0 if failed.
     */
    static int parse(String c) {
        try {
            int skipInitial, skipBetween;
            if (c.charAt(0) == '#') {
                // #RGB, #RRGGBB, #RRRGGGBBB or #RRRRGGGGBBBB. Most significant bits.
                skipInitial = 1;
                skipBetween = 0;
            } else if (c.startsWith("rgb:")) {
                // rgb:<red>/<green>/<blue> where <red>, <green>, <blue> := h | hh | hhh | hhhh. Scaled.
                skipInitial = 4;
                skipBetween = 1;
            } else {
                return 0;
            }
            int charsForColors = c.length() - skipInitial - 2 * skipBetween;
            if (charsForColors % 3 != 0) return 0; // Unequal lengths.
            int componentLength = charsForColors / 3;
            double mult = 255 / (Math.pow(2, componentLength * 4) - 1);

            int currentPosition = skipInitial;
            String rString = c.substring(currentPosition, currentPosition + componentLength);
            currentPosition += componentLength + skipBetween;
            String gString = c.substring(currentPosition, currentPosition + componentLength);
            currentPosition += componentLength + skipBetween;
            String bString = c.substring(currentPosition, currentPosition + componentLength);

            int r = (int) (Integer.parseInt(rString, 16) * mult);
            int g = (int) (Integer.parseInt(gString, 16) * mult);
            int b = (int) (Integer.parseInt(bString, 16) * mult);
            return 0xFF << 24 | r << 16 | g << 8 | b;
        } catch (NumberFormatException | IndexOutOfBoundsException e) {
            return 0;
        }
    }

    /** Try parse a color from a text parameter and into a specified index. */
    public void tryParseColor(int intoIndex, String textParameter) {
        int c = parse(textParameter);
        if (c != 0) mCurrentColors[intoIndex] = c;
    }

    /**
     * Get the perceived brightness of the color based on its RGB components.
     *
     * https://www.nbdtech.com/Blog/archive/2008/04/27/Calculating-the-Perceived-Brightness-of-a-Color.aspx
     * http://alienryderflex.com/hsp.html
     */
    public static int getPerceivedBrightnessOfColor(int color) {
        return (int)
            Math.floor(Math.sqrt(
                Math.pow(Color.red(color), 2) * 0.241 +
                    Math.pow(Color.green(color), 2) * 0.691 +
                    Math.pow(Color.blue(color), 2) * 0.068
            ));
    }
}
