import dev.yog.data.DataKind;
import dev.yog.data.DataValue;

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

    public static void main(String[] args) {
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
        System.out.println("PASS: exact typed value equality and collection keys");
    }
}
