package dev.yog.data;

/** Canonical value kinds shared with Rust; discriminants preserve the game-data schema. */
public enum DataKind {
    END(0, 0), BYTE(1, Byte.BYTES), SHORT(2, Short.BYTES),
    INT(3, Integer.BYTES), LONG(4, Long.BYTES), FLOAT(5, Float.BYTES),
    DOUBLE(6, Double.BYTES), BYTE_ARRAY(7, Integer.BYTES), STRING(8, Short.BYTES),
    LIST(9, Byte.BYTES + Integer.BYTES), COMPOUND(10, Byte.BYTES),
    INT_ARRAY(11, Integer.BYTES), LONG_ARRAY(12, Integer.BYTES);

    private static final DataKind[] TAGS = values();
    final int id;
    final int minimumWidth;

    DataKind(int id, int minimumWidth) {
        this.id = id;
        this.minimumWidth = minimumWidth;
    }

    static DataKind fromId(int id) {
        return id >= 0 && id < TAGS.length ? TAGS[id] : null;
    }
}
