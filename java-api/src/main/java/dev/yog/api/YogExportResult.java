package dev.yog.api;

import dev.yog.data.YogFrame;
import dev.yog.script.Result;
import java.util.Collections;
import java.util.Map;
import java.util.Objects;

/**
 * Rust Result<T,E> uses Schema.write()'s tagged singleton map, not a
 * positional record or a packed enum discriminator. Scalar components carry
 * their declared width even when Java's generic type is erased.
 */
public record YogExportResult<T, E>(YogExportScalar ok, Class<T> okClass,
                                    YogExportScalar error, Class<E> errorClass)
        implements YogExportType {
    private static final String OK = "ok";
    private static final String ERR = "err";

    public YogExportResult {
        Objects.requireNonNull(ok);
        Objects.requireNonNull(okClass);
        Objects.requireNonNull(error);
        Objects.requireNonNull(errorClass);
    }

    @Override public void pack(YogFrame.Packer out, Object value) {
        if (value instanceof Result.Ok<?, ?> success) {
            out.putTagged(Collections.singletonMap(OK, ok.toTagged(okClass.cast(success.Value()))));
        } else if (value instanceof Result.Err<?, ?> failure) {
            out.putTagged(Collections.singletonMap(ERR, error.toTagged(errorClass.cast(failure.Error()))));
        } else {
            throw new IllegalArgumentException("Expected Rust Result");
        }
    }

    @Override public Result<T, E> unpack(YogFrame.Unpacker in) {
        if (!(in.getTagged() instanceof Map<?, ?> map) || map.size() != 1)
            throw new IllegalArgumentException("Expected exactly one Result case");
        if (map.containsKey(OK))
            return new Result.Ok<>(decode(ok, okClass, map.get(OK)));
        if (map.containsKey(ERR))
            return new Result.Err<>(decode(error, errorClass, map.get(ERR)));
        throw new IllegalArgumentException("Unknown Result case");
    }

    private static <V> V decode(YogExportScalar type, Class<V> kind, Object value) {
        if (value == null && type != YogExportScalar.UNIT)
            throw new IllegalArgumentException("Missing Result payload");
        try {
            return kind.cast(type.fromTagged(value));
        } catch (ClassCastException ex) {
            throw new IllegalArgumentException("Wrong Result payload type", ex);
        }
    }
}
