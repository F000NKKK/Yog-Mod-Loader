package dev.yog.script.host;

/**
 * A whole number's members: Yog Script's {@code System.UInt64}, a static each, the value
 * first. Java's own types are written in full here: this package's
 * classes are named as the CLR's.
 */
public final class UInt64 {
    public static final long MinValue = 0L;
    /** All bits set: the JVM has no unsigned {@code long}; read unsigned. */
    public static final long MaxValue = -1L;

    private UInt64() {}

    // Generated primitive conversions. Fold the low bit into the shifted
    // magnitude before rounding, so even values just above a halfway point
    // round exactly once. Scaling by two is exact for this range.
    public static float ToSingle(long value) {
        return value >= 0 ? (float) value :
            (float) ((value >>> 1) | (value & 1L)) * 2.0f;
    }

    public static double ToDouble(long value) {
        return value >= 0 ? (double) value :
            (double) ((value >>> 1) | (value & 1L)) * 2.0;
    }

    // Unchecked float casts saturate, including NaN and infinities.
    // Subtracting the exact power of two preserves the high unsigned bit.
    public static long FromDouble(double value) {
        if (!(value > 0.0)) return 0L;
        if (value >= 0x1.0p64) return -1L;
        if (value >= 0x1.0p63) return ((long) (value - 0x1.0p63)) | Long.MIN_VALUE;
        return (long) value;
    }

    public static long Parse(java.lang.String s) {
        try {
            return java.lang.Long.parseUnsignedLong(s.strip());
        } catch (java.lang.NumberFormatException e) {
            throw new java.lang.IllegalArgumentException("`" + s + "` isn't a u64", e);
        }
    }

    public static java.lang.Long TryParse(java.lang.String s) {
        try {
            return Parse(s);
        } catch (java.lang.IllegalArgumentException e) {
            return null;
        }
    }

    public static int CompareTo(long value, long other) {
        return java.lang.Long.compareUnsigned(value, other);
    }

    public static boolean Equals(long value, long obj) {
        return value == obj;
    }

    /** Written by .NET format string {@code format} ({@code F2}, {@code X8}, {@code 0.00}). */
    public static java.lang.String ToString(long value, java.lang.String format) {
        return value >= 0 ? NumberFormats.integer(value, Long.SIZE, false, format) : NumberFormats.decimal(NumberFormats.unsigned(value), format);
    }

    public static java.lang.String ToString(long value) {
        return java.lang.Long.toUnsignedString(value);
    }
}
