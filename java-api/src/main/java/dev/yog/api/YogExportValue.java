package dev.yog.api;

import dev.yog.data.YogFrame;
import dev.yog.script.collections.generic.Dictionary;
import dev.yog.script.collections.generic.List;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;

/**
 * Recursive typed value description for the existing Substrate wire format.
 * Collections use their normal System carriers, not export-specific objects.
 */
public abstract class YogExportValue<T> implements YogExportDecoder<T> {
    private YogExportValue() {}

    abstract Object toTagged(Object value);
    abstract T fromTagged(Object value);
    T fromPacked(Object value) { throw new IllegalArgumentException("Expected packed scalar"); }
    @Override public abstract T unpack(YogFrame.Unpacker in);

    public static <T> YogExportValue<T> scalar(YogExportScalar kind, Class<T> carrier) {
        return new Scalar<>(kind, carrier);
    }

    public static <T> YogExportValue<T> optional(YogExportValue<T> item) {
        Objects.requireNonNull(item);
        if (item instanceof Optional<?> || item instanceof Scalar<?> scalar && scalar.kind == YogExportScalar.UNIT)
            throw new IllegalArgumentException("Optional item has no distinct JVM null representation");
        return new Optional<>(item);
    }

    public static <T> YogExportValue<List<T>> list(YogExportValue<T> item) {
        return new Sequence<>(Objects.requireNonNull(item));
    }

    public static <T> YogExportValue<Dictionary<String, T>> map(YogExportValue<T> item) {
        return new Mapping<>(Objects.requireNonNull(item));
    }

    /** An authored record with a known positional layout, but no tagged keys. */
    public static <T> YogExportValue<T> positional(Class<T> carrier, YogExportRecord layout) {
        return new Positional<>(carrier, layout);
    }

    private static final class Positional<T> extends YogExportValue<T> {
        final Class<T> carrier;
        final YogExportRecord layout;
        Positional(Class<T> carrier, YogExportRecord layout) {
            this.carrier = Objects.requireNonNull(carrier);
            this.layout = Objects.requireNonNull(layout);
        }
        @Override public void pack(YogFrame.Packer out, Object value) {
            layout.pack(out, carrier.cast(value));
        }
        @Override public T unpack(YogFrame.Unpacker in) {
            return carrier.cast(layout.unpack(in));
        }
        @Override Object toTagged(Object value) {
            throw new IllegalArgumentException("Authored positional record has no tagged keys");
        }
        @Override T fromTagged(Object value) {
            throw new IllegalArgumentException("Authored positional record has no tagged keys");
        }
    }

    /** Exact dependency-contract field keys in canonical declaration order. */
    public static <T> YogExportValue<T> record(Class<T> carrier, String[] keys,
                                                boolean[] required, YogExportValue<?>... fields) {
        return new RecordValue<>(carrier, keys, required, fields);
    }

    private static final class RecordValue<T> extends YogExportValue<T> {
        final Class<T> carrier;
        final String[] keys;
        final boolean[] required;
        final YogExportValue<?>[] fields;
        final YogExportRecord packed;

        RecordValue(Class<T> carrier, String[] keys, boolean[] required, YogExportValue<?>[] fields) {
            this.carrier = Objects.requireNonNull(carrier);
            this.keys = keys.clone();
            this.required = required.clone();
            this.fields = fields.clone();
            if (keys.length != fields.length || required.length != fields.length)
                throw new IllegalArgumentException("Export record contract arity mismatch");
            var seen = new java.util.HashSet<String>();
            for (int i = 0; i < fields.length; i++) {
                if (!seen.add(Objects.requireNonNull(this.keys[i])))
                    throw new IllegalArgumentException("Duplicate export record wire key");
                Objects.requireNonNull(this.fields[i]);
                if (!this.required[i] && !(this.fields[i] instanceof Optional<?>))
                    throw new IllegalArgumentException("Nonnullable optional field requires an explicit default contract");
            }
            packed = new YogExportRecord(carrier, this.fields);
        }

        private T checked(Object value) {
            if (!carrier.isInstance(value)) throw new IllegalArgumentException("Wrong native record carrier");
            return carrier.cast(value);
        }

        @Override public void pack(YogFrame.Packer out, Object value) {
            packed.pack(out, checked(value));
        }

        @Override public T unpack(YogFrame.Unpacker in) {
            return checked(packed.unpack(in));
        }

        @Override Object toTagged(Object value) {
            var record = checked(value);
            var result = new LinkedHashMap<String,Object>();
            for (int i = 0; i < keys.length; i++) {
                Object field = packed.readField(record, i);
                if (required[i] || field != null) result.put(keys[i], fields[i].toTagged(field));
            }
            return result;
        }

        @Override T fromTagged(Object value) {
            if (!(value instanceof Map<?,?> map)) throw new IllegalArgumentException("Expected tagged record");
            int present = 0;
            Object[] result = new Object[fields.length];
            for (int i = 0; i < keys.length; i++) {
                if (map.containsKey(keys[i])) {
                    result[i] = fields[i].fromTagged(map.get(keys[i]));
                    present++;
                } else if (required[i]) {
                    throw new IllegalArgumentException("Missing export record wire key " + keys[i]);
                }
            }
            if (present != map.size()) throw new IllegalArgumentException("Unexpected export record wire key");
            return checked(packed.construct(result));
        }
    }

    private static final class Scalar<T> extends YogExportValue<T> {
        final YogExportScalar kind;
        final Class<T> carrier;

        Scalar(YogExportScalar kind, Class<T> carrier) {
            this.kind = Objects.requireNonNull(kind);
            this.carrier = Objects.requireNonNull(carrier);
            Class<?> expected = switch (kind) {
                case I8 -> Byte.class;
                case I16 -> Short.class;
                case I32, U8, U16 -> Integer.class;
                case I64, U32, U64 -> Long.class;
                case F32 -> Float.class;
                case F64 -> Double.class;
                case BOOL -> Boolean.class;
                case STRING -> String.class;
                case UNIT -> Void.class;
            };
            if (carrier != expected) throw new IllegalArgumentException("Incorrect native scalar carrier");
        }

        private T checked(Object value) {
            if ((value == null && kind != YogExportScalar.UNIT)
                    || (value != null && !carrier.isInstance(value)))
                throw new IllegalArgumentException("Wrong native scalar value");
            return carrier.cast(value);
        }

        @Override public void pack(YogFrame.Packer out, Object value) {
            kind.pack(out, checked(value));
        }

        @Override public T unpack(YogFrame.Unpacker in) {
            return checked(kind.unpack(in));
        }

        @Override Object toTagged(Object value) {
            return kind.toTagged(checked(value));
        }

        @Override T fromTagged(Object value) {
            try {
                return checked(kind.fromTagged(value));
            } catch (ClassCastException | NullPointerException malformed) {
                throw new IllegalArgumentException("Wrong tagged scalar", malformed);
            }
        }

        @Override T fromPacked(Object value) { return checked(value); }

        boolean integer() {
            return switch (kind) {
                case I8, I16, I32, I64, U8, U16, U32, U64 -> true;
                default -> false;
            };
        }

        boolean signed() {
            return switch (kind) {
                case I8, I16, I32, I64 -> true;
                default -> false;
            };
        }
    }

    private static final class Optional<T> extends YogExportValue<T> {
        final YogExportValue<T> item;
        Optional(YogExportValue<T> item) { this.item = item; }
        @Override public void pack(YogFrame.Packer out, Object value) {
            out.putBool(value != null);
            if (value != null) item.pack(out, value);
        }
        @Override public T unpack(YogFrame.Unpacker in) {
            return in.getBool() ? item.unpack(in) : null;
        }
        @Override Object toTagged(Object value) {
            return value == null ? null : item.toTagged(value);
        }
        @Override T fromTagged(Object value) {
            return value == null ? null : item.fromTagged(value);
        }
    }

    private static final class Sequence<T> extends YogExportValue<List<T>> {
        final YogExportValue<T> item;
        Sequence(YogExportValue<T> item) { this.item = item; }

        @Override public void pack(YogFrame.Packer out, Object value) {
            if (!(value instanceof List<?> list))
                throw new IllegalArgumentException("Expected System List");
            int n = list.size();
            if (item instanceof Scalar<?> scalar) {
                if (scalar.integer()) {
                    out.putPacked(n, i -> (Long) scalar.toTagged(list.get(i)), scalar.signed());
                    return;
                }
                if (scalar.kind == YogExportScalar.F32) {
                    float[] values = new float[n];
                    for (int i = 0; i < n; i++) values[i] = (Float) scalar.checked(list.get(i));
                    out.putF32s(values);
                    return;
                }
                if (scalar.kind == YogExportScalar.F64) {
                    double[] values = new double[n];
                    for (int i = 0; i < n; i++) values[i] = (Double) scalar.checked(list.get(i));
                    out.putF64s(values);
                    return;
                }
            }
            int start = out.beginList(n);
            for (Object element : list) item.pack(out, element);
            out.end(start);
        }

        @Override public List<T> unpack(YogFrame.Unpacker in) {
            var values = new ArrayList<T>();
            if (item instanceof Scalar<?> scalar) {
                if (scalar.integer()) {
                    in.getPacked(values::ensureCapacity, (i, v) -> values.add(item.fromTagged(v)), scalar.signed());
                    return List.view(values);
                }
                if (scalar.kind == YogExportScalar.F32) {
                    for (float v : in.getF32s()) values.add(item.fromPacked(v));
                    return List.view(values);
                }
                if (scalar.kind == YogExportScalar.F64) {
                    for (double v : in.getF64s()) values.add(item.fromPacked(v));
                    return List.view(values);
                }
            }
            int n = in.count();
            int end = in.listEnd();
            for (int i = 0; i < n; i++) {
                if (!in.more(end)) throw new IllegalArgumentException("Missing list element");
                values.add(item.unpack(in));
            }
            if (in.more(end)) throw new IllegalArgumentException("Unexpected list elements");
            in.skipTo(end);
            return List.view(values);
        }

        @Override Object toTagged(Object value) {
            if (!(value instanceof List<?> list)) throw new IllegalArgumentException("Expected System List");
            var values = new ArrayList<Object>(list.size());
            for (Object element : list) values.add(item.toTagged(element));
            return values;
        }

        @Override List<T> fromTagged(Object value) {
            if (!(value instanceof java.util.List<?> list)) throw new IllegalArgumentException("Expected tagged list");
            var values = new ArrayList<T>(list.size());
            for (Object element : list) values.add(item.fromTagged(element));
            return List.view(values);
        }
    }

    private static final class Mapping<T> extends YogExportValue<Dictionary<String, T>> {
        final YogExportValue<T> item;
        Mapping(YogExportValue<T> item) { this.item = item; }

        @Override public void pack(YogFrame.Packer out, Object value) { out.putTagged(toTagged(value)); }
        @Override public Dictionary<String, T> unpack(YogFrame.Unpacker in) { return fromTagged(in.getTagged()); }

        @Override Object toTagged(Object value) {
            if (!(value instanceof Dictionary<?, ?> map)) throw new IllegalArgumentException("Expected System Dictionary");
            var keys = new ArrayList<String>(map.size());
            for (Object key : map.keySet()) {
                if (!(key instanceof String text)) throw new IllegalArgumentException("Expected string map key");
                keys.add(text);
            }
            // Rust's String ordering is UTF-8 byte order, equivalent to Unicode code point order.
            keys.sort(YogExportValue::compareKeys);
            var values = new LinkedHashMap<String,Object>();
            for (String key : keys) values.put(key, item.toTagged(map.get(key)));
            return values;
        }

        @Override Dictionary<String,T> fromTagged(Object value) {
            if (!(value instanceof Map<?, ?> map)) throw new IllegalArgumentException("Expected tagged map");
            var values = new LinkedHashMap<String,T>();
            for (var entry : map.entrySet()) {
                if (!(entry.getKey() instanceof String key)) throw new IllegalArgumentException("Expected string map key");
                values.put(key, item.fromTagged(entry.getValue()));
            }
            return Dictionary.view(values);
        }
    }

    private static int compareKeys(String a, String b) {
        for (int i = 0, j = 0; i < a.length() && j < b.length();) {
            int left = a.codePointAt(i), right = b.codePointAt(j);
            if (left != right) return Integer.compare(left, right);
            i += Character.charCount(left);
            j += Character.charCount(right);
        }
        return Integer.compare(a.length(), b.length());
    }
}
