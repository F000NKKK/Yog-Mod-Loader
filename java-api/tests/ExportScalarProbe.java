package dev.yog.api;

import dev.yog.YogBus;
import dev.yog.YogMessage;
import dev.yog.data.YogData;
import dev.yog.data.YogFrame;
import dev.yog.script.Result;
import dev.yog.script.collections.generic.Dictionary;
import dev.yog.script.collections.generic.List;
import java.util.Map;
import java.util.HexFormat;

/** Java side of the actual typed native export round trip (no Minecraft/JNI). */
public final class ExportScalarProbe {
    private static final HexFormat HEX = HexFormat.of();

    record Port(String Label, long Direction) {}
    record PipePosition(String Dim, int X, int Y, int Z) {}
    record Metadata(long Count, Port[] Ports, String[] Labels, Short Code) {}

    // A service request is a record even when it contains one argument.
    record ScalarService(byte a, short b, int c, long d, int e, int f,
                         long g, long h, float i, double j, boolean k) {}
    private static final YogExportRecord SERVICE = new YogExportRecord(ScalarService.class,
            YogExportScalar.I8, YogExportScalar.I16, YogExportScalar.I32, YogExportScalar.I64,
            YogExportScalar.U8, YogExportScalar.U16, YogExportScalar.U32, YogExportScalar.U64,
            YogExportScalar.F32, YogExportScalar.F64, YogExportScalar.BOOL);
    private static final ScalarService BOUNDARIES = new ScalarService(
            Byte.MIN_VALUE, Short.MAX_VALUE, Integer.MIN_VALUE, Long.MAX_VALUE,
            255, 65535, 4294967295L, -1L, -0.0f, Double.POSITIVE_INFINITY, true);

    record ScalarArrays(byte[] a, short[] b, int[] c, long[] d,
                        int[] e, int[] f, long[] g, long[] h,
                        float[] i, double[] j, boolean[] k) {}
    private static final YogExportRecord ARRAYS = new YogExportRecord(ScalarArrays.class,
            new YogExportArray(byte.class, YogExportScalar.I8),
            new YogExportArray(short.class, YogExportScalar.I16),
            new YogExportArray(int.class, YogExportScalar.I32),
            new YogExportArray(long.class, YogExportScalar.I64),
            new YogExportArray(int.class, YogExportScalar.U8),
            new YogExportArray(int.class, YogExportScalar.U16),
            new YogExportArray(long.class, YogExportScalar.U32),
            new YogExportArray(long.class, YogExportScalar.U64),
            new YogExportArray(float.class, YogExportScalar.F32),
            new YogExportArray(double.class, YogExportScalar.F64),
            new YogExportArray(boolean.class, YogExportScalar.BOOL));
    private static final int[] LENGTHS = {0, 1, 127, 128, 129, 300};
    private static ScalarArrays sample(int n) {
        byte[] a = new byte[n];
        short[] b = new short[n];
        int[] c = new int[n], e = new int[n], f = new int[n];
        long[] d = new long[n], g = new long[n], h = new long[n];
        float[] i = new float[n];
        double[] j = new double[n];
        boolean[] k = new boolean[n];
        for (int x = 0; x < n; x++) {
            a[x] = (byte) (x % 2 == 0 ? Byte.MIN_VALUE : Byte.MAX_VALUE);
            b[x] = (short) (x % 2 == 0 ? Short.MIN_VALUE : Short.MAX_VALUE);
            c[x] = x % 2 == 0 ? Integer.MIN_VALUE : Integer.MAX_VALUE;
            d[x] = x % 2 == 0 ? Long.MIN_VALUE : Long.MAX_VALUE;
            e[x] = x % 2 == 0 ? 255 : 0;
            f[x] = x % 2 == 0 ? 65535 : 0;
            g[x] = x % 2 == 0 ? 0xffffffffL : 0;
            h[x] = x % 2 == 0 ? -1L : 0;
            i[x] = x % 2 == 0 ? -0.0f : Float.intBitsToFloat(0x7fc00001);
            j[x] = x % 2 == 0 ? -0.0 : (n == 127 ? 1.5 : Double.longBitsToDouble(0x7ff8000000000001L));
            k[x] = x % 2 == 0;
        }
        return new ScalarArrays(a, b, c, d, e, f, g, h, i, j, k);
    }

    private static final YogExportRecord PORT = new YogExportRecord(Port.class,
            YogExportScalar.STRING, YogExportScalar.U64);
    private static final YogExportRecord META = new YogExportRecord(Metadata.class,
            YogExportScalar.U32, new YogExportArray(Port.class, PORT),
            new YogExportArray(String.class, YogExportScalar.STRING),
            new YogExportOptional(YogExportScalar.I16));
    private static final YogExportOptional OPTIONAL_META = new YogExportOptional(META);
    private static final Metadata SAMPLE = new Metadata(4294967295L,
            new Port[]{new Port("→A", -1L), new Port("↔Б", 2L)},
            new String[]{"↔Б", "→A", "↔Б"}, Short.MIN_VALUE);
    private static final Metadata EMPTY = new Metadata(0L, new Port[0], new String[0], null);

    private static final YogExportRecord PIPE_POSITION = new YogExportRecord(PipePosition.class,
            YogExportScalar.STRING, YogExportScalar.I32, YogExportScalar.I32, YogExportScalar.I32);
    private static final YogExportResult<Integer, String> BYTE_RESULT = new YogExportResult<>(
            YogExportScalar.U8, Integer.class, YogExportScalar.STRING, String.class);
    private static final YogExportResult<Void, String> UNIT_RESULT = new YogExportResult<>(
            YogExportScalar.UNIT, Void.class, YogExportScalar.STRING, String.class);
    private static final YogExportResult<Long, Double> WIDE_RESULT = new YogExportResult<>(
            YogExportScalar.U64, Long.class, YogExportScalar.F64, Double.class);
    private static final YogExportResult<Short, Float> NARROW_RESULT = new YogExportResult<>(
            YogExportScalar.I16, Short.class, YogExportScalar.F32, Float.class);

    private static final YogExportResult<Integer, String> OPTIONAL_BYTE_RESULT = new YogExportResult<>(
            YogExportScalar.U8, Integer.class, YogExportScalar.STRING, String.class, true, false);
    private static final YogExportResult<Integer, String> OPTIONAL_BOTH_RESULT = new YogExportResult<>(
            YogExportScalar.U8, Integer.class, YogExportScalar.STRING, String.class, true, true);

    private static final YogExportValue<Long> U64 = YogExportValue.scalar(YogExportScalar.U64, Long.class);
    private static final YogExportValue<List<Long>> U64_LIST = YogExportValue.list(U64);
    private static final YogExportValue<Dictionary<String,List<Long>>> NESTED_MAP =
            YogExportValue.map(YogExportValue.optional(YogExportValue.list(YogExportValue.optional(U64))));
    private static final YogExportResultType<Dictionary<String,List<Long>>,String> MAP_RESULT =
            YogExportResult.of(YogExportValue.optional(NESTED_MAP),
                    YogExportValue.scalar(YogExportScalar.STRING, String.class));

    record CollectionEntry(String Label, long Amount, List<Boolean> Flags, String Note) {}
    private static final YogExportValue<CollectionEntry> ENTRY = YogExportValue.record(
            CollectionEntry.class, new String[]{"entry-id", "amount", "flags", "comment"},
            new boolean[]{true, true, true, false},
            YogExportValue.scalar(YogExportScalar.STRING, String.class), U64,
            YogExportValue.list(YogExportValue.scalar(YogExportScalar.BOOL, Boolean.class)),
            YogExportValue.optional(YogExportValue.scalar(YogExportScalar.STRING, String.class)));
    private static final YogExportValue<List<CollectionEntry>> ENTRY_LIST = YogExportValue.list(ENTRY);
    private static final YogExportValue<Dictionary<String,List<CollectionEntry>>> ENTRY_MAP = YogExportValue.map(ENTRY_LIST);
    private static final YogExportResultType<Dictionary<String,List<CollectionEntry>>,String> ENTRY_RESULT =
            YogExportResult.of(YogExportValue.optional(ENTRY_MAP), YogExportValue.scalar(YogExportScalar.STRING, String.class));
    private static CollectionEntry entry(String label, String note) {
        return new CollectionEntry(label, -1L, List.view(java.util.List.of(true, false)), note);
    }
    private static List<CollectionEntry> entryList() {
        return List.view(java.util.List.of(entry("世界🌍", null), entry("a\0b", "")));
    }
    private static Dictionary<String,List<CollectionEntry>> entryMap() {
        var values = new Dictionary<String,List<CollectionEntry>>();
        values.Add("comment", List.view(java.util.List.of(entry("a\0b", ""))));
        values.Add("_", List.view(java.util.List.of(entry("世界🌍", null))));
        return values;
    }
    private static void recordCollectionsRejected() {
        var valid = Map.of("entry-id", "world", "amount", -1L, "flags", java.util.List.of(true, false));
        for (Object bad : new Object[] {
                Map.of("Label", "world", "amount", -1L, "flags", java.util.List.of(true, false)),
                Map.of("entry-id", "world", "amount", -1L),
                Map.of("entry-id", "world", "amount", -1L, "flags", java.util.List.of(1L)),
                Map.of("entry-id", "world", "amount", -1L, "flags", java.util.List.of(true, false), "unknown", "extra")}) {
            var p = new YogFrame.Packer();
            p.putTagged(Map.of("ok", Map.of("_", java.util.List.of(bad))));
            if (YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, p.finish()), ENTRY_RESULT) != null)
                throw new AssertionError("Malformed tagged record accepted: " + bad);
        }
        var p = new YogFrame.Packer();
        p.putTagged(Map.of("ok", Map.of("_", java.util.List.of(valid))));
        var decoded = YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, p.finish()), ENTRY_RESULT);
        if (decoded == null) throw new AssertionError("Omitted optional field was rejected");
    }

    private static Dictionary<String,List<Long>> mapSample() {
        var map = new Dictionary<String,List<Long>>();
        map.Add("🌍", List.view(java.util.List.of(3L)));
        map.Add("\uE000", List.view(java.util.List.of(2L)));
        map.Add("世界🌍", List.view(java.util.List.of(0L)));
        map.Add("$", new List<>());
        map.Add("_", null);
        map.Add("comment", List.view(java.util.Arrays.asList(null, -1L)));
        map.Add("\0", List.view(java.util.List.of(1L)));
        return map;
    }

    private static List<Long> listSample(int length) {
        var values = new List<Long>();
        for (int i = 0; i < length; i++) values.add(i % 2 == 0 ? -1L : 0L);
        return values;
    }

    private static void collectionsRejected() {
        // Erased generic Java callers can violate the checked source type.
        var raw = new Dictionary<String, Object>();
        raw.Add("value", new Object());
        try {
            NESTED_MAP.pack(new YogFrame.Packer(), raw);
            throw new AssertionError("Wrong map carrier accepted");
        } catch (IllegalArgumentException expected) { }
        try {
            U64_LIST.pack(new YogFrame.Packer(), List.view(java.util.List.of(1)));
            throw new AssertionError("Wrong integer width carrier accepted");
        } catch (IllegalArgumentException expected) { }
        var invalid = new YogFrame.Packer();
        invalid.putTagged(Map.of("ok", Map.of("value", java.util.List.of("not an integer"))));
        if (YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, invalid.finish()), MAP_RESULT) != null)
            throw new AssertionError("Wrong tagged nested payload accepted");
    }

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
            request(new YogExportType[]{META}, SAMPLE);
            request(new YogExportType[]{OPTIONAL_META}, (Object) null);
            request(new YogExportType[]{META}, EMPTY);
            request(new YogExportType[]{YogExportScalar.STRING, OPTIONAL_META, YogExportScalar.U64},
                    "before", SAMPLE, -1L);
            request(new YogExportType[]{YogExportScalar.U8}, 255);
            request(new YogExportType[]{YogExportScalar.STRING}, "@ошибка🌍");
            request(new YogExportType[]{UNIT_RESULT}, new Result.Ok<Void, String>(null));
            request(new YogExportType[]{BYTE_RESULT}, new Result.Err<Integer, String>("@ошибка🌍"));
            request(new YogExportType[]{WIDE_RESULT}, new Result.Ok<Long, Double>(-1L));
            request(new YogExportType[]{NARROW_RESULT}, new Result.Err<Short, Float>(-0.0f));
            request(new YogExportType[]{YogExportScalar.STRING, PIPE_POSITION, YogExportScalar.U8},
                    "redstone", new PipePosition("minecraft:overworld", Integer.MIN_VALUE, 64, Integer.MAX_VALUE), 255);
            request(new YogExportType[]{YogExportScalar.STRING, PIPE_POSITION, YogExportScalar.U8, YogExportScalar.U8},
                    "redstone", new PipePosition("minecraft:overworld", Integer.MIN_VALUE, 64, Integer.MAX_VALUE), 255, 0);
            request(new YogExportType[]{OPTIONAL_BYTE_RESULT}, new Result.Ok<Integer, String>(null));
            request(new YogExportType[]{OPTIONAL_BYTE_RESULT}, new Result.Ok<Integer, String>(0));
            request(new YogExportType[]{OPTIONAL_BYTE_RESULT}, new Result.Ok<Integer, String>(255));
            request(new YogExportType[]{OPTIONAL_BYTE_RESULT}, new Result.Err<Integer, String>("@ошибка🌍"));
            request(new YogExportType[]{OPTIONAL_BOTH_RESULT}, new Result.Err<Integer, String>(null));
            request(new YogExportType[]{SERVICE}, BOUNDARIES);
            for (int n : LENGTHS) request(new YogExportType[]{ARRAYS}, sample(n));
            request(new YogExportType[]{NESTED_MAP}, mapSample());
            request(new YogExportType[]{NESTED_MAP}, new Dictionary<String,List<Long>>());
            request(new YogExportType[]{MAP_RESULT}, new Result.Ok<Dictionary<String,List<Long>>,String>(mapSample()));
            request(new YogExportType[]{MAP_RESULT}, new Result.Ok<Dictionary<String,List<Long>>,String>(null));
            request(new YogExportType[]{MAP_RESULT}, new Result.Ok<Dictionary<String,List<Long>>,String>(new Dictionary<>()));
            request(new YogExportType[]{MAP_RESULT}, new Result.Err<Dictionary<String,List<Long>>,String>("@ошибка🌍"));
            for (int n : LENGTHS) request(new YogExportType[]{U64_LIST}, listSample(n));
            request(new YogExportType[]{ENTRY_LIST}, entryList());
            request(new YogExportType[]{ENTRY_MAP}, entryMap());
            request(new YogExportType[]{ENTRY_MAP}, new Dictionary<String,List<CollectionEntry>>());
            request(new YogExportType[]{ENTRY_RESULT}, new Result.Ok<Dictionary<String,List<CollectionEntry>>,String>(entryMap()));
            request(new YogExportType[]{ENTRY_RESULT}, new Result.Ok<Dictionary<String,List<CollectionEntry>>,String>(null));
            request(new YogExportType[]{ENTRY_RESULT}, new Result.Ok<Dictionary<String,List<CollectionEntry>>,String>(new Dictionary<>()));
            request(new YogExportType[]{ENTRY_RESULT}, new Result.Err<Dictionary<String,List<CollectionEntry>>,String>("@ошибка🌍"));
            return;
        }
        checkRead(args[0], YogExportScalar.U64, -1L);
        checkRead(args[1], YogExportScalar.U64, -1L);
        for (int i = 2; i < 5; i++) checkRead(args[i], YogExportScalar.BOOL, true);
        checkRead(args[5], YogExportScalar.UNIT, null);
        checkMetadata(args[6], SAMPLE);
        checkMetadata(args[7], EMPTY);
        checkRead(args[8], OPTIONAL_META, null);
        checkRead(args[9], YogExportScalar.BOOL, true);
        checkRead(args[10], BYTE_RESULT, new Result.Ok<Integer, String>(255));
        checkRead(args[11], BYTE_RESULT, new Result.Err<Integer, String>("@ошибка🌍"));
        checkRead(args[12], UNIT_RESULT, new Result.Ok<Void, String>(null));
        checkRead(args[13], BYTE_RESULT, new Result.Err<Integer, String>("@ошибка🌍"));
        checkRead(args[14], WIDE_RESULT, new Result.Ok<Long, Double>(-1L));
        checkRead(args[15], NARROW_RESULT, new Result.Err<Short, Float>(-0.0f));
        checkRead(args[16], BYTE_RESULT, new Result.Ok<Integer, String>(255));
        checkRead(args[17], UNIT_RESULT, new Result.Err<Void, String>("@нет сети🌍"));
        checkRead(args[18], OPTIONAL_BYTE_RESULT, new Result.Ok<Integer, String>(null));
        checkRead(args[19], OPTIONAL_BYTE_RESULT, new Result.Ok<Integer, String>(0));
        checkRead(args[20], OPTIONAL_BYTE_RESULT, new Result.Ok<Integer, String>(255));
        checkRead(args[21], OPTIONAL_BYTE_RESULT, new Result.Err<Integer, String>("@ошибка🌍"));
        checkRead(args[22], OPTIONAL_BOTH_RESULT, new Result.Err<Integer, String>(null));
        checkRead(args[23], SERVICE, BOUNDARIES);
        for (int x = 0; x < LENGTHS.length; x++) {
            // Both native and JVM writers produce the same canonical bytes.
            var p = new YogFrame.Packer();
            ARRAYS.pack(p, sample(LENGTHS[x]));
            if (!HEX.formatHex(p.finish()).equals(args[24 + x]))
                throw new AssertionError("Native array wire mismatch: " + LENGTHS[x]);
            var in = new YogFrame.Unpacker(HEX.parseHex(args[24 + x]));
            var decoded = (ScalarArrays) ARRAYS.unpack(in);
            in.finish();
            p = new YogFrame.Packer();
            ARRAYS.pack(p, decoded);
            if (!HEX.formatHex(p.finish()).equals(args[24 + x]))
                throw new AssertionError("JVM decoded array wire mismatch: " + LENGTHS[x]);
        }
        var invalid = new YogFrame.Packer();
        invalid.putInts(new int[] {0, 256}, false);
        try {
            new YogExportArray(int.class, YogExportScalar.U8)
                    .unpack(new YogFrame.Unpacker(invalid.finish()));
            throw new AssertionError("Invalid u8 array accepted");
        } catch (IllegalArgumentException expected) { }

        if (!new Result.Ok<Integer, String>(null).equals(YogExportCalls.tryReadReply(
                    YogMessage.of(YogBus.OK, HEX.parseHex(args[18])), OPTIONAL_BYTE_RESULT))
                || YogExportCalls.tryReadReply(YogMessage.of(YogBus.NO_HANDLER), OPTIONAL_BYTE_RESULT) != null)
            throw new AssertionError("Present null success was confused with transport failure");
        var badOptional = new YogFrame.Packer();
        badOptional.putTagged(Map.of("ok", 256));
        if (YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, badOptional.finish()), OPTIONAL_BYTE_RESULT) != null)
            throw new AssertionError("Out-of-range nullable result accepted");
        checkRead(args[30], NESTED_MAP, mapSample());
        checkRead(args[31], NESTED_MAP, new Dictionary<String,List<Long>>());
        checkRead(args[32], MAP_RESULT, new Result.Ok<Dictionary<String,List<Long>>,String>(mapSample()));
        checkRead(args[33], MAP_RESULT, new Result.Ok<Dictionary<String,List<Long>>,String>(null));
        checkRead(args[34], MAP_RESULT, new Result.Ok<Dictionary<String,List<Long>>,String>(new Dictionary<>()));
        checkRead(args[35], MAP_RESULT, new Result.Err<Dictionary<String,List<Long>>,String>("@ошибка🌍"));
        for (int i = 0; i < LENGTHS.length; i++) checkRead(args[36+i], U64_LIST, listSample(LENGTHS[i]));
        checkRead(args[42], ENTRY_LIST, entryList());
        checkRead(args[43], ENTRY_MAP, entryMap());
        checkRead(args[44], ENTRY_MAP, new Dictionary<String,List<CollectionEntry>>());
        checkRead(args[45], ENTRY_RESULT, new Result.Ok<Dictionary<String,List<CollectionEntry>>,String>(entryMap()));
        checkRead(args[46], ENTRY_RESULT, new Result.Ok<Dictionary<String,List<CollectionEntry>>,String>(null));
        checkRead(args[47], ENTRY_RESULT, new Result.Ok<Dictionary<String,List<CollectionEntry>>,String>(new Dictionary<>()));
        checkRead(args[48], ENTRY_RESULT, new Result.Err<Dictionary<String,List<CollectionEntry>>,String>("@ошибка🌍"));
        recordCollectionsRejected();
        collectionsRejected();
        optionalResultTransport(args);
        malformedResultRejected();
        malformedUnsignedRejected();
        narrowRangeRejected();
        malformedRecordRejected();
        System.out.println("PASS");
    }

    private static void request(YogExportType[] types, Object... values) {
        var p = new YogFrame.Packer();
        YogExportCalls.packRequest(p, types, values);
        System.out.println(HEX.formatHex(p.finish()));
    }

    private static void checkRead(String bytes, YogExportType type, Object expected) {
        Object found = YogExportCalls.readReply(new YogFrame.Unpacker(HEX.parseHex(bytes)), type);
        if (!java.util.Objects.equals(found, expected)) {
            throw new AssertionError(type + " decoded " + found + ", expected " + expected);
        }
    }

    private static void checkMetadata(String bytes, Metadata expected) {
        Metadata found = (Metadata) YogExportCalls.readReply(new YogFrame.Unpacker(HEX.parseHex(bytes)), OPTIONAL_META);
        if (found.Count() != expected.Count()
                || !java.util.Arrays.equals(found.Ports(), expected.Ports())
                || !java.util.Arrays.equals(found.Labels(), expected.Labels())
                || !java.util.Objects.equals(found.Code(), expected.Code())) {
            throw new AssertionError("Native metadata mismatch: " + found);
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

    private static void malformedRecordRejected() {
        var p = new YogFrame.Packer();
        int at = p.begin();
        p.putI(1);
        p.end(at);
        try {
            YogExportCalls.readReply(new YogFrame.Unpacker(p.finish()), META);
            throw new AssertionError("Truncated metadata accepted");
        } catch (IllegalArgumentException expected) { }
        var extra = new YogFrame.Packer();
        at = extra.begin();
        extra.putStr("same");
        extra.putI(0);
        extra.putBool(true);
        extra.end(at);
        try {
            YogExportCalls.readReply(new YogFrame.Unpacker(extra.finish()), PORT);
            throw new AssertionError("Extra record field accepted");
        } catch (IllegalArgumentException expected) { }
    }

    private static void optionalResultTransport(String[] args) {
        var success = YogMessage.of(YogBus.OK, HEX.parseHex(args[10]));
        var failure = YogMessage.of(YogBus.OK, HEX.parseHex(args[11]));
        var unit = YogMessage.of(YogBus.OK, HEX.parseHex(args[12]));
        var unitError = YogMessage.of(YogBus.OK, HEX.parseHex(args[17]));
        if (!new Result.Ok<Integer, String>(255).equals(YogExportCalls.tryReadReply(success, BYTE_RESULT))
                || !new Result.Err<Integer, String>("@ошибка🌍").equals(YogExportCalls.tryReadReply(failure, BYTE_RESULT))
                || !new Result.Ok<Void, String>(null).equals(YogExportCalls.tryReadReply(unit, UNIT_RESULT))
                || !new Result.Err<Void, String>("@нет сети🌍").equals(YogExportCalls.tryReadReply(unitError, UNIT_RESULT))) {
            throw new AssertionError("Optional transport erased an actual business result");
        }
        for (int status : new int[]{YogBus.NO_HANDLER, YogBus.FAILED, YogBus.BAD_PAYLOAD, YogBus.CANCELLED, YogBus.OK}) {
            if (YogExportCalls.tryReadReply(YogMessage.of(status), BYTE_RESULT) != null)
                throw new AssertionError("Empty transport was accepted: " + status);
            if (status != YogBus.OK
                    && YogExportCalls.tryReadReply(YogMessage.of(status, success.bytes()), BYTE_RESULT) != null)
                throw new AssertionError("Failed status carrying bytes was accepted: " + status);
        }
        for (Object bad : new Object[] {Map.of(), Map.of("unknown", 1),
                Map.of("ok", 1, "err", "bad"), Map.of("ok", 256), Map.of("ok", -1),
                Map.of("ok", true), Map.of("err", 42),
                java.util.Collections.singletonMap("ok", null),
                Map.of("err", "@item:minecraft:stone"), true}) {
            var p = new YogFrame.Packer();
            p.putTagged(bad);
            if (YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, p.finish()), BYTE_RESULT) != null)
                throw new AssertionError("Malformed optional Result accepted: " + bad);
        }
        var trailing = new YogFrame.Packer();
        trailing.putTagged(Map.of("ok", 1));
        trailing.putBool(true);
        if (YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, trailing.finish()), BYTE_RESULT) != null
                || YogExportCalls.tryReadReply(YogMessage.of(YogBus.OK, HEX.parseHex("ff")), BYTE_RESULT) != null)
            throw new AssertionError("Malformed frame was accepted");
    }

    private static void malformedResultRejected() {
        for (Object bad : new Object[] {Map.of(), Map.of("unknown", 1),
                Map.of("ok", 1, "err", "bad"), Map.of("ok", 256), Map.of("ok", -1),
                Map.of("ok", true), Map.of("err", 42),
                java.util.Collections.singletonMap("ok", null),
                Map.of("err", "@item:minecraft:stone"), true}) {
            var p = new YogFrame.Packer();
            p.putTagged(bad);
            try {
                YogExportCalls.readReply(new YogFrame.Unpacker(p.finish()), BYTE_RESULT);
                throw new AssertionError("Malformed Result accepted: " + bad);
            } catch (IllegalArgumentException expected) { }
        }
        var p = new YogFrame.Packer();
        p.putTagged(Map.of("ok", true));
        try {
            YogExportCalls.readReply(new YogFrame.Unpacker(p.finish()), UNIT_RESULT);
            throw new AssertionError("Non-unit Result success accepted");
        } catch (IllegalArgumentException expected) { }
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
