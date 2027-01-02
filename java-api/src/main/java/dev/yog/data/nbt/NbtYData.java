package dev.yog.data.nbt;

import dev.yog.data.YogData;

import java.io.IOException;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

/** Typed game values in ordinary Yog Data, with no embedded NBT or SNBT. */
public final class NbtYData {
    private static final int MAX_DEPTH = 512;

    private NbtYData() {}

    public static byte[] encode(NbtValue value, NbtBinary.Limits limits) throws IOException {
        var nodes = new ArrayList<Object>();
        push(value, 1, limits.maxValues(), nodes);
        byte[] bytes = YogData.encode(nodes);
        if (bytes.length > limits.maxBytes()) throw new IOException("YData byte limit");
        return bytes;
    }

    public static NbtValue decode(byte[] bytes, NbtBinary.Limits limits) throws IOException {
        if (bytes.length > limits.maxBytes()) throw new IOException("YData byte limit");
        List<?> nodes;
        try {
            nodes = list(YogData.decode(bytes));
        } catch (YogData.DecodeException error) {
            throw new IOException("Invalid Yog Data", error);
        }
        if (nodes.size() > limits.maxValues()) throw new IOException("YData value limit");
        var decoder = new Decoder();
        for (int i = nodes.size() - 1; i >= 0; i--) {
            decoder.read(nodes.get(i));
        }
        if (decoder.stack.size() != 1) throw invalid();
        return decoder.stack.pop().value();
    }

    private static IOException invalid() { return new IOException("Invalid typed Yog Data value"); }

    private static void depth(NbtTag tag, int depth) throws IOException {
        if (depth > MAX_DEPTH && (tag == NbtTag.COMPOUND || tag == NbtTag.LIST)) {
            throw new IOException("YData depth limit");
        }
    }

    private static String spell(String text) throws IOException {
        if (text.codePoints().anyMatch(unit -> unit >= Character.MIN_SURROGATE && unit <= Character.MAX_SURROGATE)) {
            throw invalid();
        }
        return text.startsWith("@") ? "@" + text : text;
    }

    private static Object payload(NbtValue value) throws IOException {
        return switch (value.tag()) {
            case END -> throw invalid();
            case BYTE -> (long) value.asByte();
            case SHORT -> (long) value.asShort();
            case INT -> (long) value.asInt();
            case LONG -> value.asLong();
            case FLOAT -> (long) Float.floatToRawIntBits(value.asFloat());
            case DOUBLE -> Double.doubleToRawLongBits(value.asDouble());
            case STRING -> spell(value.asString());
            case BYTE_ARRAY -> value.payload();
            case INT_ARRAY -> YogData.listOf((int[]) value.payload());
            case LONG_ARRAY -> YogData.listOf((long[]) value.payload());
            case LIST -> List.of((long) value.asList().tag().id, (long) value.asList().values().size());
            case COMPOUND -> {
                var keys = new ArrayList<>(value.asCompound().keySet());
                keys.sort(NbtBinary::compareUnicode);
                var names = new ArrayList<String>(keys.size());
                for (String key : keys) names.add(spell(key));
                yield names;
            }
        };
    }

    private record Pending(NbtValue value, int depth) {}

    private static void push(NbtValue root, int depth, int max, List<Object> nodes) throws IOException {
        var stack = new ArrayDeque<Pending>();
        stack.push(new Pending(root, depth));
        while (!stack.isEmpty()) {
            var pending = stack.pop();
            var value = pending.value();
            depth(value.tag(), pending.depth());
            int children = switch (value.tag()) {
                case COMPOUND -> value.asCompound().size();
                case LIST -> value.asList().values().size();
                default -> 0;
            };
            if ((long) nodes.size() + stack.size() + 1 + children > max) {
                throw new IOException("YData value limit");
            }
            Object data = payload(value);
            nodes.add(List.of((long) value.tag().id, data));
            int next = pending.depth() + 1;
            if (value.tag() == NbtTag.COMPOUND) {
                var names = list(data);
                for (int i = names.size() - 1; i >= 0; i--) {
                    stack.push(new Pending(value.asCompound().get(text(names.get(i))), next));
                }
            } else if (value.tag() == NbtTag.LIST) {
                var elements = value.asList().values();
                for (int i = elements.size() - 1; i >= 0; i--) stack.push(new Pending(elements.get(i), next));
            }
        }
    }

    private static List<?> list(Object value) throws IOException {
        if (value instanceof List<?> items) return items;
        throw invalid();
    }

    private static List<?> pair(Object value) throws IOException {
        var items = list(value);
        if (items.size() != 2) throw invalid();
        return items;
    }

    private static long integer(Object value, long min, long max) throws IOException {
        if (value instanceof Long number && number >= min && number <= max) return number;
        throw invalid();
    }

    private static long integer(Object value) throws IOException {
        return integer(value, Long.MIN_VALUE, Long.MAX_VALUE);
    }

    private static NbtTag tag(Object value) throws IOException {
        var tag = NbtTag.fromId((int) integer(value, 0, 12));
        if (tag == null) throw invalid();
        return tag;
    }

    private static String text(Object value) throws IOException {
        if (!(value instanceof String text)) throw invalid();
        if (text.startsWith("@@")) return text.substring(1);
        if (text.startsWith("@")) throw invalid();
        return text;
    }

    private static int[] ints(Object value) throws IOException {
        var items = list(value);
        var values = new int[items.size()];
        for (int i = 0; i < values.length; i++) values[i] = (int) integer(items.get(i), Integer.MIN_VALUE, Integer.MAX_VALUE);
        return values;
    }

    private static long[] longs(Object value) throws IOException {
        var items = list(value);
        var values = new long[items.size()];
        for (int i = 0; i < values.length; i++) values[i] = integer(items.get(i));
        return values;
    }

    private record Subtree(NbtValue value, int depth) {}

    private static final class Decoder {
        private final ArrayDeque<Subtree> stack = new ArrayDeque<>();
        private int depth;

        void read(Object node) throws IOException {
            var row = pair(node);
            var tag = tag(row.get(0));
            Object value = row.get(1);
            depth = 0;
            NbtValue decoded = switch (tag) {
                case END -> throw invalid();
                case BYTE -> NbtValue.of((byte) integer(value, Byte.MIN_VALUE, Byte.MAX_VALUE));
                case SHORT -> NbtValue.of((short) integer(value, Short.MIN_VALUE, Short.MAX_VALUE));
                case INT -> NbtValue.of((int) integer(value, Integer.MIN_VALUE, Integer.MAX_VALUE));
                case LONG -> NbtValue.of(integer(value));
                case FLOAT -> NbtValue.of(Float.intBitsToFloat((int) integer(value, Integer.MIN_VALUE, Integer.MAX_VALUE)));
                case DOUBLE -> NbtValue.of(Double.longBitsToDouble(integer(value)));
                case STRING -> NbtValue.of(text(value));
                case BYTE_ARRAY -> {
                    if (!(value instanceof byte[] bytes)) throw invalid();
                    yield NbtValue.owned(bytes);
                }
                case INT_ARRAY -> NbtValue.owned(ints(value));
                case LONG_ARRAY -> NbtValue.owned(longs(value));
                case COMPOUND -> compound(value);
                case LIST -> elements(value);
            };
            stack.push(new Subtree(decoded, depth));
        }

        private NbtValue pop() throws IOException {
            var child = stack.poll();
            if (child == null) throw invalid();
            depth = Math.max(depth, child.depth() + 1);
            if (depth > MAX_DEPTH) throw new IOException("YData depth limit");
            return child.value();
        }

        private NbtValue compound(Object value) throws IOException {
            var keys = list(value);
            if (keys.size() > stack.size()) throw invalid();
            var fields = new HashMap<String, NbtValue>();
            depth = 1;
            for (Object key : keys) {
                if (fields.put(text(key), pop()) != null) throw invalid();
            }
            return NbtValue.compound(fields);
        }

        private NbtValue elements(Object value) throws IOException {
            var shape = pair(value);
            var kind = tag(shape.get(0));
            int count = (int) integer(shape.get(1), 0, stack.size());
            var values = new ArrayList<NbtValue>();
            depth = 1;
            for (int i = 0; i < count; i++) {
                var child = pop();
                if (child.tag() != kind) throw invalid();
                values.add(child);
            }
            return NbtValue.list(kind, values);
        }
    }
}
