import dev.yog.data.DataKind;
import dev.yog.data.DataLimits;
import dev.yog.data.DataValue;
import dev.yog.data.NbtBinary;

import java.util.HashSet;
import java.util.List;
import java.util.Map;

/** The same typed equality contract as the native data-value regression. */
public final class DataValueProbe {
    private static void distinct(DataValue left, DataValue right) {
        if (left.equals(right) || right.equals(left)) throw new AssertionError("distinct values");
    }

    private static void equal(DataValue left, DataValue right) {
        if (!left.equals(right) || !right.equals(left) || left.hashCode() != right.hashCode()) {
            throw new AssertionError("equal values and hashes");
        }
    }

    private static void compoundMerge() throws java.io.IOException {
        var untouched = DataValue.of(new byte[]{4, 5, 6});
        var original = DataValue.compound(Map.of(
                "nested", DataValue.compound(Map.of("keep", DataValue.of((short) 1), "replace", DataValue.of(3))),
                "array", DataValue.of(new int[]{1, 2}),
                "unchanged", untouched,
                "scalar", DataValue.of((byte) 9),
                "list", DataValue.list(DataKind.INT, List.of())));
        var patch = DataValue.compound(Map.of(
                "nested", DataValue.compound(Map.of("replace", DataValue.of(7L), "added", DataValue.of("new"))),
                "array", DataValue.of(new long[]{8}),
                "scalar", DataValue.compound(Map.of()),
                "list", DataValue.list(DataKind.END, List.of())));
        var merged = original.merged(patch);
        equal(merged, DataValue.compound(Map.of(
                "nested", DataValue.compound(Map.of("keep", DataValue.of((short) 1), "replace", DataValue.of(7L), "added", DataValue.of("new"))),
                "array", DataValue.of(new long[]{8}),
                "unchanged", untouched,
                "scalar", DataValue.compound(Map.of()),
                "list", DataValue.list(DataKind.END, List.of()))));
        if (merged.field("unchanged") != untouched || merged.merged(DataValue.compound(Map.of())) != merged) {
            throw new AssertionError("immutable values should be shared");
        }
        equal(original.field("nested").field("replace"), DataValue.of(3));
        if (original.field("nested").field("added") != null || patch.field("nested").field("keep") != null) {
            throw new AssertionError("mutated input");
        }
        equal(merged, NbtBinary.readNetwork(NbtBinary.writeNetwork(merged), DataLimits.defaults()));
        if (merged.merged(DataValue.of(0)) != null || DataValue.of(0).merged(merged) != null) {
            throw new AssertionError("accepted noncompound root");
        }
    }

    private static void everyKindMerge() {
        var values = List.of(
                DataValue.of((byte) -1), DataValue.of((short) -2), DataValue.of(-3), DataValue.of(-4L),
                DataValue.of(Float.intBitsToFloat(0x7fc00001)), DataValue.of(-0.0),
                DataValue.of(new byte[]{-1}), DataValue.of("🧪"),
                DataValue.list(DataKind.LONG, List.of()), DataValue.compound(Map.of("old", DataValue.of(1))),
                DataValue.of(new int[]{-2}), DataValue.of(new long[]{Long.MAX_VALUE}));
        for (var previous : values) {
            for (var next : values) {
                var actual = DataValue.compound(Map.of("field", previous))
                        .merged(DataValue.compound(Map.of("field", next)));
                equal(actual.field("field"), next);
            }
        }
    }

    public static void main(String[] args) throws java.io.IOException {
        var a = DataValue.of(Float.intBitsToFloat(0x7fc00001));
        var b = DataValue.of(Float.intBitsToFloat(0x7fc00002));
        equal(a, DataValue.of(Float.intBitsToFloat(0x7fc00001)));
        distinct(a, b);
        var c = DataValue.of(Double.longBitsToDouble(0x7ff8000000000001L));
        var d = DataValue.of(Double.longBitsToDouble(0x7ff8000000000002L));
        equal(c, DataValue.of(Double.longBitsToDouble(0x7ff8000000000001L)));
        distinct(c, d);
        distinct(DataValue.of(0.0f), DataValue.of(-0.0f));
        distinct(DataValue.of(0.0), DataValue.of(-0.0));
        distinct(DataValue.of((byte) 1), DataValue.of((short) 1));
        distinct(DataValue.of(new int[]{1}), DataValue.of(new long[]{1}));
        distinct(DataValue.list(DataKind.END, List.of()), DataValue.list(DataKind.INT, List.of()));
        distinct(DataValue.list(DataKind.FLOAT, List.of(a)), DataValue.list(DataKind.FLOAT, List.of(b)));
        distinct(DataValue.compound(Map.of("x", a)), DataValue.compound(Map.of("x", b)));
        equal(DataValue.compound(Map.of("x", a, "y", c)), DataValue.compound(Map.of("y", c, "x", a)));
        var keys = new HashSet<DataValue>();
        keys.add(DataValue.compound(Map.of("x", a)));
        keys.add(DataValue.compound(Map.of("x", DataValue.of(Float.intBitsToFloat(0x7fc00001)))));
        keys.add(DataValue.compound(Map.of("x", b)));
        keys.add(DataValue.of(0.0f));
        keys.add(DataValue.of(-0.0f));
        if (keys.size() != 4 || !keys.contains(DataValue.compound(Map.of("x", a)))) {
            throw new AssertionError("exact collection keys");
        }
        compoundMerge();
        everyKindMerge();
        System.out.println("PASS: exact typed value equality, collection keys and compound merge");
    }
}
