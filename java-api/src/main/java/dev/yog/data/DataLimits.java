package dev.yog.data;

/** Resource budgets for untrusted typed game data. */
public record DataLimits(int maxBytes, int maxValues) {
    private static final int DEFAULT_BYTES = 16 * 1024 * 1024;
    private static final int DEFAULT_VALUES = 1_000_000;

    public DataLimits {
        if (maxBytes < 0 || maxValues < 0) throw new IllegalArgumentException("Negative data budget");
    }

    public static DataLimits defaults() { return new DataLimits(DEFAULT_BYTES, DEFAULT_VALUES); }
}
