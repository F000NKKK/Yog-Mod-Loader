package dev.yog.api;

import dev.yog.data.YogFrame;
import java.lang.reflect.Array;
import java.util.Objects;

/** A Rust vector with ordinary (not packed numeric) elements, mapped to a JVM array. */
public record YogExportArray(Class<?> elementClass, YogExportType item) implements YogExportType {
    public YogExportArray {
        Objects.requireNonNull(elementClass);
        Objects.requireNonNull(item);
        if (item != YogExportScalar.STRING && !(item instanceof YogExportRecord))
            throw new IllegalArgumentException("Unsupported native export array element");
    }

    @Override public void pack(YogFrame.Packer out, Object value) {
        int n = Array.getLength(value);
        int start = out.beginList(n);
        for (int i = 0; i < n; i++) item.pack(out, Array.get(value, i));
        out.end(start);
    }

    @Override public Object unpack(YogFrame.Unpacker in) {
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
}
