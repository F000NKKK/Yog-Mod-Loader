import dev.yog.data.DataLimits;
import dev.yog.data.NbtBinary;
import dev.yog.data.DataKind;
import dev.yog.data.DataValue;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;

/** Checks the real JVM codec against the same wire fixtures as yog-data. */
public final class NbtBinaryProbe {
    private static final DataLimits LIMITS = DataLimits.defaults();

    private static void check(boolean value, String message) {
        if (!value) throw new AssertionError(message);
    }

    private interface Checked { void run() throws IOException; }

    private static void reject(Checked action) throws IOException {
        try {
            action.run();
            throw new AssertionError("Invalid input accepted");
        } catch (IOException expected) {
            // Expected codec failure, not a VM allocation or stack failure.
        }
    }

    public static void main(String[] args) throws IOException {
        Path fixtures = Path.of(args[0]);
        var hex = HexFormat.of();
        byte[] named = hex.parseHex(Files.readString(fixtures.resolve("nbt_java_named.hex")).trim());
        var root = NbtBinary.readNamed(named, LIMITS);
        check(root.name().equals("root🌍"), "named root");
        var fields = root.value().asCompound();
        check(fields.size() == 13 && fields.get("byte").asByte() == Byte.MIN_VALUE, "byte");
        check(fields.get("short").asShort() == Short.MIN_VALUE, "short");
        check(fields.get("int").asInt() == Integer.MIN_VALUE, "int");
        check(fields.get("long").asLong() == Long.MAX_VALUE, "long");
        check(Float.floatToRawIntBits(fields.get("float").asFloat()) == 0x80000000, "signed zero");
        check(fields.get("double").asDouble() == Double.POSITIVE_INFINITY, "double");
        check(fields.get("string").asString().equals("a\0é玩家🌍"), "modified UTF");
        check(fields.get("empty").asList().kind() == DataKind.COMPOUND, "empty list type");
        check(fields.get("list").asList().values().get(1).asShort() == -2, "list");
        check(fields.get("nested").asCompound().get("x").asDouble() == -1.25, "nested");
        check(Arrays.equals(fields.get("bytes").asBytes(), new byte[] {Byte.MIN_VALUE, 0, Byte.MAX_VALUE}), "bytes");
        check(fields.get("ints").asInts()[2] == Integer.MAX_VALUE, "int array");
        check(fields.get("longs").asLongs()[0] == Long.MIN_VALUE, "long array");
        check(Arrays.equals(named, NbtBinary.writeNamed(root)), "named bytes");
        for (int end = 0; end < named.length; end++) {
            byte[] truncated = Arrays.copyOf(named, end);
            reject(() -> NbtBinary.readNamed(truncated, LIMITS));
        }

        int checked = 0;
        for (String line : Files.readAllLines(fixtures.resolve("snbt_1_21_5.tsv"))) {
            var cells = line.split("\t", 2);
            if (cells[1].equals("ERROR")) continue;
            byte[] wire = hex.parseHex(cells[1]);
            var decoded = NbtBinary.readNetwork(wire, LIMITS);
            check(Arrays.equals(wire, NbtBinary.writeNetwork(decoded)), cells[0]);
            checked++;
        }
        check(checked == 96, "Minecraft corpus coverage");

        for (String invalid : List.of("0a0e", "0300", "0a070000ffffffff00", "0a0c00007fffffff00",
                "0a090000000000000100", "0a0800017800010000", "0a080001780002c18100",
                "0a080001780003eda0bc00", "0a080001780004f09f8c8d00", "0a080001780003e0808000", "0a0000")) {
            reject(() -> NbtBinary.readNetwork(hex.parseHex(invalid), LIMITS));
        }
        byte[] wire = NbtBinary.writeNetwork(root.value());
        reject(() -> NbtBinary.readNetwork(wire, new DataLimits(wire.length - 1, 100)));
        reject(() -> NbtBinary.readNetwork(wire, new DataLimits(wire.length, 2)));
        check(NbtBinary.readNetwork(hex.parseHex("0a0100017801010001780200"), LIMITS)
                .asCompound().get("x").asByte() == 2, "duplicate names");

        var raw = DataValue.compound(Map.of("f", DataValue.of(Float.intBitsToFloat(0x7fc01234)),
                "d", DataValue.of(Double.longBitsToDouble(0xfff8123456789abCL))));
        byte[] exact = NbtBinary.writeNetwork(raw);
        check(Arrays.equals(exact, NbtBinary.writeNetwork(NbtBinary.readNetwork(exact, LIMITS))), "NaN bits");
        for (int i = 0; i < 511; i++) raw = DataValue.compound(Map.of("x", raw));
        byte[] deep = NbtBinary.writeNetwork(raw);
        NbtBinary.readNetwork(deep, LIMITS);
        var tooDeep = DataValue.compound(Map.of("x", raw));
        reject(() -> NbtBinary.writeNetwork(tooDeep));
        byte[] overDepth = hex.parseHex("0a" + "0a0000".repeat(512) + "00".repeat(513));
        reject(() -> NbtBinary.readNetwork(overDepth, LIMITS));
        var order = DataValue.compound(Map.of("\uE000", DataValue.of(1), "🌍", DataValue.of(2)));
        byte[] ordered = NbtBinary.writeNetwork(order);
        check(hex.formatHex(ordered).startsWith("0a030003ee808000000001"), "scalar sort");
        reject(() -> NbtBinary.writeNamed(new NbtBinary.Named("\ud800", order)));
        var source = new int[] {1, 2};
        var array = DataValue.of(source);
        source[0] = 3;
        array.asInts()[1] = 4;
        check(array.equals(DataValue.of(new int[] {1, 2})), "immutable arrays");
        try {
            DataValue.list(DataKind.BYTE, List.of(DataValue.of(1)));
            throw new AssertionError("Mixed list accepted");
        } catch (IllegalArgumentException expected) {
            // Exact tag matters even for numeric values.
        }
    }
}
