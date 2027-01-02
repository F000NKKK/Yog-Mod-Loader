package dev.yog.script.collections;

/** Internal encoding for storage that reserves Java's null to mean absence. */
public final class NullableStorage {
    private static final Object NULL = new Object();

    private NullableStorage() {}

    public static Object encode(Object value) {
        return value == null ? NULL : value;
    }

    // Only the original typed values and the private sentinel enter storage.
    @SuppressWarnings("unchecked")
    public static <T> T decode(Object stored) {
        return stored == NULL ? null : (T) stored;
    }
}
