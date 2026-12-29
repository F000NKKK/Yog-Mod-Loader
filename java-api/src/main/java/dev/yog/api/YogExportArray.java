package dev.yog.api;

import dev.yog.data.YogFrame;
import java.lang.reflect.Array;
import java.util.Objects;

/** A Rust vector with exact element layout, mapped to a JVM array. */
public record YogExportArray(Class<?> elementClass, YogExportType item) implements YogExportType {
    public YogExportArray {
        Objects.requireNonNull(elementClass);
        Objects.requireNonNull(item);
        if (item instanceof YogExportScalar kind) {
            Class<?> expected = switch (kind) {
                case I8 -> byte.class;
                case I16 -> short.class;
                case I32, U8, U16 -> int.class;
                case I64, U32, U64 -> long.class;
                case F32 -> float.class;
                case F64 -> double.class;
                case BOOL -> boolean.class;
                case STRING -> String.class;
                case UNIT -> throw new IllegalArgumentException("Unit has no array element");
            };
            if (elementClass != expected) throw new IllegalArgumentException("Incorrect native array carrier");
        } else if (!(item instanceof YogExportRecord)) {
            throw new IllegalArgumentException("Unsupported native export array element");
        }
    }

    @Override public void pack(YogFrame.Packer out, Object value) {
        if (item instanceof YogExportScalar kind) {
            switch (kind) {
                case I8, I16, I32, I64, U8, U16, U32, U64 -> {
                    out.putPacked(Array.getLength(value), i -> checked(kind, Array.getLong(value, i)), signed(kind));
                    return;
                }
                case F32 -> { out.putF32s((float[]) value); return; }
                case F64 -> { out.putF64s((double[]) value); return; }
                case BOOL, STRING -> { }
                case UNIT -> throw new IllegalArgumentException("Unit has no array element");
            }
        }
        int n = Array.getLength(value);
        int start = out.beginList(n);
        for (int i = 0; i < n; i++) item.pack(out, Array.get(value, i));
        out.end(start);
    }

    @Override public Object unpack(YogFrame.Unpacker in) {
        if (item instanceof YogExportScalar kind) {
            switch (kind) {
                case I8, I16, I32, I64, U8, U16, U32, U64 -> {
                    Object[] values = new Object[1];
                    in.getPacked(n -> values[0] = Array.newInstance(elementClass, n),
                            (i, v) -> setInteger(kind, values[0], i, checked(kind, v)), signed(kind));
                    return values[0];
                }
                case F32 -> { return in.getF32s(); }
                case F64 -> { return in.getF64s(); }
                case BOOL, STRING -> { }
                case UNIT -> throw new IllegalArgumentException("Unit has no array element");
            }
        }
        int n = in.count();
        int end = in.listEnd();
        Object values = Array.newInstance(elementClass, n);
        for (int i = 0; i < n; i++) {
            if (!in.more(end)) throw new IllegalArgumentException("Missing native export array element");
            Array.set(values, i, item.unpack(in));
        }
        if (in.more(end)) throw new IllegalArgumentException("Unexpected native export array elements");
        in.skipTo(end);
        return values;
    }

    private static boolean signed(YogExportScalar kind) {
        return switch (kind) {
            case I8, I16, I32, I64 -> true;
            default -> false;
        };
    }

    private static void setInteger(YogExportScalar kind, Object target, int index, long value) {
        switch (kind) {
            case I8 -> ((byte[]) target)[index] = (byte) value;
            case I16 -> ((short[]) target)[index] = (short) value;
            case I32, U8, U16 -> ((int[]) target)[index] = (int) value;
            case I64, U32, U64 -> ((long[]) target)[index] = value;
            default -> throw new AssertionError(kind);
        }
    }

    private static long checked(YogExportScalar kind, long value) {
        return switch (kind) {
            case I8 -> range(value, Byte.MIN_VALUE, Byte.MAX_VALUE);
            case I16 -> range(value, Short.MIN_VALUE, Short.MAX_VALUE);
            case I32 -> range(value, Integer.MIN_VALUE, Integer.MAX_VALUE);
            case U8 -> range(value, 0, 0xFFL);
            case U16 -> range(value, 0, 0xFFFFL);
            case U32 -> range(value, 0, 0xFFFFFFFFL);
            case I64, U64 -> value;
            default -> throw new AssertionError(kind);
        };
    }

    private static long range(long value, long min, long max) {
        if (value < min || value > max) throw new IllegalArgumentException("Native array element outside its range");
        return value;
    }
}
