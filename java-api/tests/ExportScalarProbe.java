package dev.yog.api;

import dev.yog.data.YogData;
import dev.yog.data.YogFrame;
import java.util.HexFormat;

/** Java side of the actual native export scalar round trip (no Minecraft/JNI). */
public final class ExportScalarProbe {
    private static final HexFormat HEX = HexFormat.of();

    public static void main(String[] args) {
        if (args.length == 0) {
            request(new YogExportScalar[0]);
            request(new YogExportScalar[]{YogExportScalar.U64}, -1L);
            request(new YogExportScalar[]{YogExportScalar.U8, YogExportScalar.U16,
                    YogExportScalar.U32, YogExportScalar.U64}, 255, 65535, 4294967295L, -1L);
            request(new YogExportScalar[]{YogExportScalar.I8, YogExportScalar.I16,
                    YogExportScalar.I32, YogExportScalar.I64},
                    Byte.MIN_VALUE, Short.MIN_VALUE, Integer.MIN_VALUE, Long.MIN_VALUE);
            request(new YogExportScalar[]{YogExportScalar.F32, YogExportScalar.F64,
                    YogExportScalar.BOOL, YogExportScalar.STRING}, -0.0f, Double.POSITIVE_INFINITY, true, "Привет");
            request(new YogExportScalar[]{YogExportScalar.U8}, 255);
            return;
        }
        checkRead(args[0], YogExportScalar.U64, -1L);
        checkRead(args[1], YogExportScalar.U64, -1L);
        for (int i = 2; i < 5; i++) checkRead(args[i], YogExportScalar.BOOL, true);
        checkRead(args[5], YogExportScalar.UNIT, null);
        malformedUnsignedRejected();
        narrowRangeRejected();
        System.out.println("PASS");
    }

    private static void request(YogExportScalar[] types, Object... values) {
        var p = new YogFrame.Packer();
        YogExportCalls.packRequest(p, types, values);
        System.out.println(HEX.formatHex(p.finish()));
    }

    private static void checkRead(String bytes, YogExportScalar type, Object expected) {
        Object found = YogExportCalls.readReply(new YogFrame.Unpacker(HEX.parseHex(bytes)), type);
        if (!java.util.Objects.equals(found, expected)) {
            throw new AssertionError(type + " decoded " + found + ", expected " + expected);
        }
    }

    private static void malformedUnsignedRejected() {
        // Nine continuation bytes, the tenth contains more than the one
        // remaining bit, then the empty string-table trailer.
        byte[] bad = HEX.parseHex("ffffffffffffffffff0200");
        try {
            YogExportCalls.readReply(new YogFrame.Unpacker(bad), YogExportScalar.U64);
            throw new AssertionError("overflowed unsigned varint was accepted");
        } catch (YogData.DecodeException expected) { }
        // The trailer is LEB128 read in reverse, with the same 64-bit bound.
        byte[] badTrailer = HEX.parseHex("02ffffffffffffffffff");
        try {
            new YogFrame.Unpacker(badTrailer);
            throw new AssertionError("overflowed frame trailer was accepted");
        } catch (YogData.DecodeException expected) { }
    }

    private static void narrowRangeRejected() {
        var p = new YogFrame.Packer();
        p.putI(256);
        try {
            YogExportCalls.readReply(new YogFrame.Unpacker(p.finish()), YogExportScalar.U8);
            throw new AssertionError("out-of-range u8 reply was accepted");
        } catch (IllegalArgumentException expected) { }
    }
}
