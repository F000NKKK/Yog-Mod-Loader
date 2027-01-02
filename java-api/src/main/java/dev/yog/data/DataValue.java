package dev.yog.data;

import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * An immutable typed game value, independent of Minecraft storage encoding.
 * The value kind preserves numeric width, primitive arrays and typed empty lists.
 * Equality compares exact stored values, including floating-point bit patterns,
 * rather than arithmetic floating-point equality.
 */
public final class DataValue {
    private final DataKind tag;
    private final Object payload;

    private DataValue(DataKind tag, Object payload) {
        this.tag = tag;
        this.payload = payload;
    }

    public DataKind kind() { return tag; }
    public static DataValue of(byte value) { return new DataValue(DataKind.BYTE, value); }
    public static DataValue of(short value) { return new DataValue(DataKind.SHORT, value); }
    public static DataValue of(int value) { return new DataValue(DataKind.INT, value); }
    public static DataValue of(long value) { return new DataValue(DataKind.LONG, value); }
    public static DataValue of(float value) { return new DataValue(DataKind.FLOAT, value); }
    public static DataValue of(double value) { return new DataValue(DataKind.DOUBLE, value); }
    public static DataValue of(String value) { return new DataValue(DataKind.STRING, Objects.requireNonNull(value)); }
    public static DataValue of(byte[] value) { return owned(value.clone()); }
    public static DataValue of(int[] value) { return owned(value.clone()); }
    public static DataValue of(long[] value) { return owned(value.clone()); }

    // Only the decoder may transfer freshly allocated arrays without copying.
    static DataValue owned(byte[] value) { return new DataValue(DataKind.BYTE_ARRAY, value); }
    static DataValue owned(int[] value) { return new DataValue(DataKind.INT_ARRAY, value); }
    static DataValue owned(long[] value) { return new DataValue(DataKind.LONG_ARRAY, value); }

    public static DataValue list(DataKind tag, List<DataValue> values) {
        return new DataValue(DataKind.LIST, new DataList(tag, values));
    }

    public static DataValue compound(Map<String, DataValue> fields) {
        return new DataValue(DataKind.COMPOUND, Map.copyOf(fields));
    }

    /**
     * Merge two compound roots without changing either immutable input.
     * Compound children are combined recursively; other values (including
     * arrays and typed lists) replace the old value whole.
     * Returns null if either root is not a compound.
     */
    public DataValue merged(DataValue patch) {
        if (tag != DataKind.COMPOUND || patch == null || patch.tag != DataKind.COMPOUND) return null;
        if (patch.asCompound().isEmpty()) return this;
        var fields = new HashMap<>(asCompound());
        patch.asCompound().forEach((key, value) -> fields.merge(key, value, (previous, next) -> {
            var combined = previous.merged(next);
            return combined == null ? next : combined;
        }));
        return compound(fields);
    }

    /** A named child, or null when the value is not a compound or the key is absent. */
    public DataValue field(String name) {
        return tag == DataKind.COMPOUND ? asCompound().get(name) : null;
    }

    // Nullable, exact-kind accessors; never coerce a numeric value.
    public Byte tryByte() { return tag == DataKind.BYTE ? asByte() : null; }
    public Short tryShort() { return tag == DataKind.SHORT ? asShort() : null; }
    public Integer tryInt() { return tag == DataKind.INT ? asInt() : null; }
    public Long tryLong() { return tag == DataKind.LONG ? asLong() : null; }
    public Float tryFloat() { return tag == DataKind.FLOAT ? asFloat() : null; }
    public Double tryDouble() { return tag == DataKind.DOUBLE ? asDouble() : null; }

    public byte asByte() { return (Byte) payload; }
    public short asShort() { return (Short) payload; }
    public int asInt() { return (Integer) payload; }
    public long asLong() { return (Long) payload; }
    public float asFloat() { return (Float) payload; }
    public double asDouble() { return (Double) payload; }
    public String asString() { return (String) payload; }
    public byte[] asBytes() { return ((byte[]) payload).clone(); }
    public int[] asInts() { return ((int[]) payload).clone(); }
    public long[] asLongs() { return ((long[]) payload).clone(); }
    public DataList asList() { return (DataList) payload; }

    // Only compound() constructs this payload and it copies a typed map.
    @SuppressWarnings("unchecked")
    public Map<String, DataValue> asCompound() { return (Map<String, DataValue>) payload; }

    // The encoder borrows this immutable payload without copying arrays.
    Object payload() { return payload; }

    @Override public boolean equals(Object other) {
        if (!(other instanceof DataValue value) || tag != value.tag) return false;
        return switch (tag) {
            case FLOAT -> Float.floatToRawIntBits(asFloat()) == Float.floatToRawIntBits(value.asFloat());
            case DOUBLE -> Double.doubleToRawLongBits(asDouble()) == Double.doubleToRawLongBits(value.asDouble());
            default -> Objects.deepEquals(payload, value.payload);
        };
    }

    @Override public int hashCode() {
        int hash = switch (tag) {
            case FLOAT -> Float.floatToRawIntBits(asFloat());
            case DOUBLE -> Long.hashCode(Double.doubleToRawLongBits(asDouble()));
            case BYTE_ARRAY -> Arrays.hashCode((byte[]) payload);
            case INT_ARRAY -> Arrays.hashCode((int[]) payload);
            case LONG_ARRAY -> Arrays.hashCode((long[]) payload);
            default -> payload.hashCode();
        };
        return tag.hashCode() ^ hash;
    }
}
