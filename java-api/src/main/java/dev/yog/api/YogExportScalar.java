package dev.yog.api;

import dev.yog.data.YogFrame;

/**
 * An explicitly typed scalar in a Rust export's packed frame. Java's boxed
 * types alone can't distinguish signed and unsigned Yog Script numbers.
 * Native scalar integers all use zigzag over their i64 bits; unsigned
 * lists have a different packed representation and are intentionally absent.
 */
public enum YogExportScalar implements YogExportType {
    I8, I16, I32, I64, U8, U16, U32, U64, F32, F64, BOOL, STRING, UNIT;

    @Override public void pack(YogFrame.Packer out, Object value) {
        switch (this) {
            case I8 -> out.putI(checkedSigned(value, Byte.MIN_VALUE, Byte.MAX_VALUE));
            case I16 -> out.putI(checkedSigned(value, Short.MIN_VALUE, Short.MAX_VALUE));
            case I32 -> out.putI(checkedSigned(value, Integer.MIN_VALUE, Integer.MAX_VALUE));
            case I64 -> out.putI(((Number) value).longValue());
            case U8 -> out.putI(checkedUnsigned(value, 0xFFL));
            case U16 -> out.putI(checkedUnsigned(value, 0xFFFFL));
            case U32 -> out.putI(checkedUnsigned(value, 0xFFFFFFFFL));
            case U64 -> out.putI(((Number) value).longValue());
            case F32 -> out.putF32((Float) value);
            case F64 -> out.putF64((Double) value);
            case BOOL -> out.putBool((Boolean) value);
            case STRING -> out.putStr((String) value);
            case UNIT -> {
                if (value != null) throw new IllegalArgumentException("Unit has no value");
                out.putTagged(null);
            }
        }
    }

    @Override public Object unpack(YogFrame.Unpacker in) {
        return switch (this) {
            case I8 -> (byte) signed(in.getI(), Byte.MIN_VALUE, Byte.MAX_VALUE);
            case I16 -> (short) signed(in.getI(), Short.MIN_VALUE, Short.MAX_VALUE);
            case I32 -> (int) signed(in.getI(), Integer.MIN_VALUE, Integer.MAX_VALUE);
            case I64 -> in.getI();
            case U8 -> (int) unsigned(in.getI(), 0xFFL);
            case U16 -> (int) unsigned(in.getI(), 0xFFFFL);
            case U32 -> unsigned(in.getI(), 0xFFFFFFFFL);
            case U64 -> in.getI();
            case F32 -> in.getF32();
            case F64 -> in.getF64();
            case BOOL -> in.getBool();
            case STRING -> in.getStr();
            case UNIT -> {
                if (in.getTagged() != null) throw new IllegalArgumentException("Expected unit reply");
                yield null;
            }
        };
    }

    /** The canonical untyped value produced by Rust Schema.write(), not a packed scalar. */
    Object toTagged(Object value) {
        if (value == null && this != UNIT) throw new IllegalArgumentException("Missing Result payload");
        return switch (this) {
            case I8 -> checkedSigned(value, Byte.MIN_VALUE, Byte.MAX_VALUE);
            case I16 -> checkedSigned(value, Short.MIN_VALUE, Short.MAX_VALUE);
            case I32 -> checkedSigned(value, Integer.MIN_VALUE, Integer.MAX_VALUE);
            case I64, U64 -> ((Number) value).longValue();
            case U8 -> checkedUnsigned(value, 0xFFL);
            case U16 -> checkedUnsigned(value, 0xFFFFL);
            case U32 -> checkedUnsigned(value, 0xFFFFFFFFL);
            case F32 -> (double) (Float) value;
            case F64 -> (Double) value;
            case BOOL -> (Boolean) value;
            case STRING -> {
                String text = (String) value;
                String typed = dev.yog.YogNames.Sep.TYPED;
                yield text.startsWith(typed) ? typed + text : text;
            }
            case UNIT -> {
                if (value != null) throw new IllegalArgumentException("Unit has no value");
                yield null;
            }
        };
    }

    /** Decode canonical tagged scalar payloads without silently narrowing integers. */
    Object fromTagged(Object value) {
        return switch (this) {
            case I8 -> (byte) signed(taggedInteger(value), Byte.MIN_VALUE, Byte.MAX_VALUE);
            case I16 -> (short) signed(taggedInteger(value), Short.MIN_VALUE, Short.MAX_VALUE);
            case I32 -> (int) signed(taggedInteger(value), Integer.MIN_VALUE, Integer.MAX_VALUE);
            case I64, U64 -> taggedInteger(value);
            case U8 -> (int) unsigned(taggedInteger(value), 0xFFL);
            case U16 -> (int) unsigned(taggedInteger(value), 0xFFFFL);
            case U32 -> unsigned(taggedInteger(value), 0xFFFFFFFFL);
            case F32 -> ((Double) value).floatValue();
            case F64 -> (Double) value;
            case BOOL -> (Boolean) value;
            case STRING -> {
                String text = (String) value;
                String typed = dev.yog.YogNames.Sep.TYPED;
                if (!text.startsWith(typed)) yield text;
                if (!text.startsWith(typed + typed)) throw new IllegalArgumentException("Expected plain tagged text");
                yield text.substring(typed.length());
            }
            case UNIT -> {
                if (value != null) throw new IllegalArgumentException("Expected tagged unit");
                yield null;
            }
        };
    }

    private static long taggedInteger(Object value) {
        if (!(value instanceof Long n)) throw new IllegalArgumentException("Expected tagged integer");
        return n;
    }

    private static long checkedSigned(Object value, long min, long max) {
        return signed(((Number) value).longValue(), min, max);
    }

    private static long checkedUnsigned(Object value, long max) {
        return unsigned(((Number) value).longValue(), max);
    }

    private static long signed(long value, long min, long max) {
        if (value < min || value > max) throw new IllegalArgumentException("Signed scalar outside its range");
        return value;
    }

    private static long unsigned(long bits, long max) {
        if (Long.compareUnsigned(bits, max) > 0) throw new IllegalArgumentException("Unsigned scalar outside its range");
        return bits;
    }
}
