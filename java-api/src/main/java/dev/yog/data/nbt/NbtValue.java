package dev.yog.data.nbt;

import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * An immutable, typed NBT payload, independent of the Minecraft version.
 * The wire tag preserves numeric width, primitive arrays and typed empty lists.
 */
public final class NbtValue {
    /** A homogeneous list retains its element tag even when empty. */
    public record Elements(NbtTag tag, List<NbtValue> values) {
        public Elements {
            Objects.requireNonNull(tag);
            values = List.copyOf(values);
            if (values.stream().anyMatch(value -> value.tag != tag)) {
                throw new IllegalArgumentException("Heterogeneous NBT list");
            }
        }
    }

    private final NbtTag tag;
    private final Object payload;

    private NbtValue(NbtTag tag, Object payload) {
        this.tag = tag;
        this.payload = payload;
    }

    public NbtTag tag() { return tag; }
    public static NbtValue of(byte value) { return new NbtValue(NbtTag.BYTE, value); }
    public static NbtValue of(short value) { return new NbtValue(NbtTag.SHORT, value); }
    public static NbtValue of(int value) { return new NbtValue(NbtTag.INT, value); }
    public static NbtValue of(long value) { return new NbtValue(NbtTag.LONG, value); }
    public static NbtValue of(float value) { return new NbtValue(NbtTag.FLOAT, value); }
    public static NbtValue of(double value) { return new NbtValue(NbtTag.DOUBLE, value); }
    public static NbtValue of(String value) { return new NbtValue(NbtTag.STRING, Objects.requireNonNull(value)); }
    public static NbtValue of(byte[] value) { return owned(value.clone()); }
    public static NbtValue of(int[] value) { return owned(value.clone()); }
    public static NbtValue of(long[] value) { return owned(value.clone()); }

    // Only the decoder may transfer freshly allocated arrays without copying.
    static NbtValue owned(byte[] value) { return new NbtValue(NbtTag.BYTE_ARRAY, value); }
    static NbtValue owned(int[] value) { return new NbtValue(NbtTag.INT_ARRAY, value); }
    static NbtValue owned(long[] value) { return new NbtValue(NbtTag.LONG_ARRAY, value); }

    public static NbtValue list(NbtTag tag, List<NbtValue> values) {
        return new NbtValue(NbtTag.LIST, new Elements(tag, values));
    }

    public static NbtValue compound(Map<String, NbtValue> fields) {
        return new NbtValue(NbtTag.COMPOUND, Map.copyOf(fields));
    }

    /** A named child, or null when the value is not a compound or the key is absent. */
    public NbtValue field(String name) {
        return tag == NbtTag.COMPOUND ? asCompound().get(name) : null;
    }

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
    public Elements asList() { return (Elements) payload; }

    // Only compound() constructs this payload and it copies a typed map.
    @SuppressWarnings("unchecked")
    public Map<String, NbtValue> asCompound() { return (Map<String, NbtValue>) payload; }

    // The encoder borrows this immutable payload without copying arrays.
    Object payload() { return payload; }

    @Override public boolean equals(Object other) {
        return other instanceof NbtValue value && tag == value.tag && Objects.deepEquals(payload, value.payload);
    }

    @Override public int hashCode() {
        int hash = switch (tag) {
            case BYTE_ARRAY -> Arrays.hashCode((byte[]) payload);
            case INT_ARRAY -> Arrays.hashCode((int[]) payload);
            case LONG_ARRAY -> Arrays.hashCode((long[]) payload);
            default -> payload.hashCode();
        };
        return tag.hashCode() ^ hash;
    }
}
