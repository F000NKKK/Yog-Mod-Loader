package dev.yog.api;

import dev.yog.data.YogFrame;
import java.util.Objects;

/** Rust Option<T>, represented by a nullable Yog Script value. */
public record YogExportOptional(YogExportType item) implements YogExportType {
    public YogExportOptional {
        Objects.requireNonNull(item);
        if (item instanceof YogExportOptional || item == YogExportScalar.UNIT)
            throw new IllegalArgumentException("Optional item has no distinct JVM null representation");
    }

    @Override public void pack(YogFrame.Packer out, Object value) {
        out.putBool(value != null);
        if (value != null) item.pack(out, value);
    }

    @Override public Object unpack(YogFrame.Unpacker in) {
        return in.getBool() ? item.unpack(in) : null;
    }
}
