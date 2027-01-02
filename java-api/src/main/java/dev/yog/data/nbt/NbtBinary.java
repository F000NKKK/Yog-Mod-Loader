package dev.yog.data.nbt;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;

/** Uncompressed big-endian NBT. The named and anonymous roots are distinct. */
public final class NbtBinary {
    private static final int MAX_DEPTH = 512;
    private static final int DEFAULT_BYTES = 16 * 1024 * 1024;
    private static final int DEFAULT_VALUES = 1_000_000;

    /** Bounds untrusted payloads before allocating collections. */
    public record Limits(int maxBytes, int maxValues) {
        public Limits {
            if (maxBytes < 0 || maxValues < 0) throw new IllegalArgumentException("Negative NBT budget");
        }

        public static Limits defaults() { return new Limits(DEFAULT_BYTES, DEFAULT_VALUES); }
    }

    /** Named file root, not used for anonymous network payloads. */
    public record Named(String name, NbtValue value) {}

    private NbtBinary() {}

    public static NbtValue readNetwork(byte[] bytes, Limits limits) throws IOException {
        var reader = new Reader(bytes, limits);
        reader.root();
        var value = reader.compound(1);
        reader.finish();
        return value;
    }

    public static Named readNamed(byte[] bytes, Limits limits) throws IOException {
        var reader = new Reader(bytes, limits);
        reader.root();
        var name = reader.string();
        var value = reader.compound(1);
        reader.finish();
        return new Named(name, value);
    }

    public static byte[] writeNetwork(NbtValue value) throws IOException {
        var writer = new Writer();
        writer.compound(value, 1);
        return writer.bytes.toByteArray();
    }

    public static byte[] writeNamed(Named root) throws IOException {
        var writer = new Writer();
        writer.string(root.name());
        writer.compound(root.value(), 1);
        return writer.bytes.toByteArray();
    }

    private static void validateUnicode(String value) throws IOException {
        if (value.codePoints().anyMatch(unit -> unit >= Character.MIN_SURROGATE && unit <= Character.MAX_SURROGATE)) {
            throw new IOException("Unpaired surrogate in NBT string");
        }
    }

    private static void depth(int depth) throws IOException {
        if (depth > MAX_DEPTH) throw new IOException("NBT depth limit");
    }

    private static final class Reader {
        private final DataInputStream input;
        private final byte[] bytes;
        private int remainingValues;

        Reader(byte[] bytes, Limits limits) throws IOException {
            if (bytes.length > limits.maxBytes()) throw new IOException("NBT byte limit");
            this.bytes = bytes;
            input = new DataInputStream(new ByteArrayInputStream(bytes));
            remainingValues = limits.maxValues();
        }

        void root() throws IOException {
            if (tag() != NbtTag.COMPOUND) throw new IOException("NBT root must be compound");
            consume();
        }

        void consume() throws IOException {
            if (remainingValues == 0) throw new IOException("NBT value limit");
            remainingValues--;
        }

        void finish() throws IOException {
            if (input.available() != 0) throw new IOException("Trailing NBT input");
        }

        NbtTag tag() throws IOException {
            var tag = NbtTag.fromId(input.readUnsignedByte());
            if (tag == null) throw new IOException("Invalid NBT tag");
            return tag;
        }

        String string() throws IOException {
            int start = bytes.length - input.available();
            String value = input.readUTF();
            validateUnicode(value);
            // DataInput accepts some overlong encodings; the shared wire contract does not.
            var canonical = new ByteArrayOutputStream();
            new DataOutputStream(canonical).writeUTF(value);
            int end = bytes.length - input.available();
            byte[] expected = canonical.toByteArray();
            if (!Arrays.equals(bytes, start, end, expected, 0, expected.length)) {
                throw new IOException("Noncanonical modified UTF-8");
            }
            return value;
        }

        int length(int width) throws IOException {
            int count = input.readInt();
            if (count < 0 || (long) count * width > input.available()) {
                throw new IOException("Invalid NBT collection length");
            }
            return count;
        }

        NbtValue compound(int depth) throws IOException {
            depth(depth);
            var fields = new HashMap<String, NbtValue>();
            for (var tag = tag(); tag != NbtTag.END; tag = tag()) {
                fields.put(string(), value(tag, depth + 1));
            }
            return NbtValue.compound(fields);
        }

        NbtValue list(int depth) throws IOException {
            depth(depth);
            var tag = tag();
            int count = length(tag.minimumWidth);
            if (count > remainingValues || tag == NbtTag.END && count != 0) {
                throw new IOException("Invalid NBT list length or value limit");
            }
            var values = new ArrayList<NbtValue>();
            for (int i = 0; i < count; i++) values.add(value(tag, depth + 1));
            return NbtValue.list(tag, values);
        }

        NbtValue intArray() throws IOException {
            var values = new int[length(Integer.BYTES)];
            for (int i = 0; i < values.length; i++) values[i] = input.readInt();
            return NbtValue.owned(values);
        }

        NbtValue longArray() throws IOException {
            var values = new long[length(Long.BYTES)];
            for (int i = 0; i < values.length; i++) values[i] = input.readLong();
            return NbtValue.owned(values);
        }

        NbtValue value(NbtTag tag, int depth) throws IOException {
            consume();
            return switch (tag) {
                case END -> throw new IOException("NBT End is not a value");
                case BYTE -> NbtValue.of(input.readByte());
                case SHORT -> NbtValue.of(input.readShort());
                case INT -> NbtValue.of(input.readInt());
                case LONG -> NbtValue.of(input.readLong());
                case FLOAT -> NbtValue.of(input.readFloat());
                case DOUBLE -> NbtValue.of(input.readDouble());
                case BYTE_ARRAY -> NbtValue.owned(input.readNBytes(length(Byte.BYTES)));
                case STRING -> NbtValue.of(string());
                case LIST -> list(depth);
                case COMPOUND -> compound(depth);
                case INT_ARRAY -> intArray();
                case LONG_ARRAY -> longArray();
            };
        }
    }

    private static final class Writer {
        private final ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        private final DataOutputStream output = new DataOutputStream(bytes);

        Writer() throws IOException {
            output.writeByte(NbtTag.COMPOUND.id);
        }

        void string(String value) throws IOException {
            validateUnicode(value);
            output.writeUTF(value);
        }

        void compound(NbtValue value, int depth) throws IOException {
            depth(depth);
            if (value.tag() != NbtTag.COMPOUND) throw new IOException("NBT compound required");
            // Rust's BTreeMap orders UTF-8 lexicographically, i.e. by Unicode scalar.
            var entries = new ArrayList<>(value.asCompound().entrySet());
            entries.sort(Map.Entry.comparingByKey(NbtBinary::compareUnicode));
            for (var entry : entries) {
                output.writeByte(entry.getValue().tag().id);
                string(entry.getKey());
                value(entry.getValue(), depth + 1);
            }
            output.writeByte(NbtTag.END.id);
        }

        void list(NbtValue.Elements list, int depth) throws IOException {
            depth(depth);
            output.writeByte(list.tag().id);
            output.writeInt(list.values().size());
            for (var value : list.values()) value(value, depth + 1);
        }

        void bytes(byte[] values) throws IOException {
            output.writeInt(values.length);
            output.write(values);
        }

        void ints(int[] values) throws IOException {
            output.writeInt(values.length);
            for (int value : values) output.writeInt(value);
        }

        void longs(long[] values) throws IOException {
            output.writeInt(values.length);
            for (long value : values) output.writeLong(value);
        }

        void value(NbtValue value, int depth) throws IOException {
            switch (value.tag()) {
                case END -> throw new IOException("NBT End is not a value");
                case BYTE -> output.writeByte(value.asByte());
                case SHORT -> output.writeShort(value.asShort());
                case INT -> output.writeInt(value.asInt());
                case LONG -> output.writeLong(value.asLong());
                case FLOAT -> output.writeInt(Float.floatToRawIntBits(value.asFloat()));
                case DOUBLE -> output.writeLong(Double.doubleToRawLongBits(value.asDouble()));
                case BYTE_ARRAY -> bytes((byte[]) value.payload());
                case STRING -> string(value.asString());
                case LIST -> list(value.asList(), depth);
                case COMPOUND -> compound(value, depth);
                case INT_ARRAY -> ints((int[]) value.payload());
                case LONG_ARRAY -> longs((long[]) value.payload());
            }
        }
    }

    private static int compareUnicode(String a, String b) {
        int i = 0;
        int j = 0;
        while (i < a.length() && j < b.length()) {
            int ca = a.codePointAt(i);
            int cb = b.codePointAt(j);
            if (ca != cb) return Integer.compare(ca, cb);
            i += Character.charCount(ca);
            j += Character.charCount(cb);
        }
        return Integer.compare(a.length() - i, b.length() - j);
    }
}
