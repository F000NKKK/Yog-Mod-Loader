package dev.yog.api;

import dev.yog.data.YogFrame;
import dev.yog.script.Result;
import java.util.Collections;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;

/**
 * Rust Result<T,E> uses Schema.write()'s tagged singleton map, not a
 * positional record or a packed enum discriminator. Scalar components carry
 * their declared width even when Java's generic type is erased.
 */
public record YogExportResult<T, E>(YogExportScalar ok, Class<T> okClass,
                                    YogExportScalar error, Class<E> errorClass,
                                    boolean nullableOk, boolean nullableError)
        implements YogExportResultType<T, E> {
    private static final String OK = "ok";
    private static final String ERR = "err";

    /** Preserve the original scalar descriptor constructor and accessors. */
    public YogExportResult(YogExportScalar ok, Class<T> okClass,
                           YogExportScalar error, Class<E> errorClass) {
        this(ok, okClass, error, errorClass, false, false);
    }

    public YogExportResult {
        Objects.requireNonNull(ok);
        Objects.requireNonNull(okClass);
        Objects.requireNonNull(error);
        Objects.requireNonNull(errorClass);
        if ((nullableOk && ok == YogExportScalar.UNIT) || (nullableError && error == YogExportScalar.UNIT))
            throw new IllegalArgumentException("Optional unit has no distinct tagged null representation");
    }

    /** Recursive result components use the same tagged singleton map. */
    public static <T,E> YogExportResultType<T,E> of(YogExportValue<T> ok, YogExportValue<E> error) {
        Objects.requireNonNull(ok);
        Objects.requireNonNull(error);
        return new YogExportResultType<>() {
            @Override public void pack(YogFrame.Packer out, Object value) {
                packResult(out, value, ok::toTagged, error::toTagged);
            }
            @Override public Result<T,E> unpack(YogFrame.Unpacker in) {
                return unpackResult(in, ok::fromTagged, error::fromTagged);
            }
        };
    }

    @Override public void pack(YogFrame.Packer out, Object value) {
        packResult(out, value, v -> encode(ok, okClass, nullableOk, v),
                v -> encode(error, errorClass, nullableError, v));
    }

    @Override public Result<T, E> unpack(YogFrame.Unpacker in) {
        return unpackResult(in, v -> decode(ok, okClass, nullableOk, v),
                v -> decode(error, errorClass, nullableError, v));
    }

    private static void packResult(YogFrame.Packer out, Object value,
            Function<Object,Object> ok, Function<Object,Object> error) {
        if (value instanceof Result.Ok<?, ?> success) {
            out.putTagged(Collections.singletonMap(OK, ok.apply(success.Value())));
        } else if (value instanceof Result.Err<?, ?> failure) {
            out.putTagged(Collections.singletonMap(ERR, error.apply(failure.Error())));
        } else {
            throw new IllegalArgumentException("Expected Rust Result");
        }
    }

    private static <T,E> Result<T,E> unpackResult(YogFrame.Unpacker in,
            Function<Object,T> ok, Function<Object,E> error) {
        if (!(in.getTagged() instanceof Map<?, ?> map) || map.size() != 1)
            throw new IllegalArgumentException("Expected exactly one Result case");
        if (map.containsKey(OK)) return new Result.Ok<>(ok.apply(map.get(OK)));
        if (map.containsKey(ERR)) return new Result.Err<>(error.apply(map.get(ERR)));
        throw new IllegalArgumentException("Unknown Result case");
    }

    private static <V> Object encode(YogExportScalar type, Class<V> kind, boolean nullable, Object value) {
        if (nullable && value == null) return null;
        return type.toTagged(kind.cast(value));
    }

    private static <V> V decode(YogExportScalar type, Class<V> kind, boolean nullable, Object value) {
        if (nullable && value == null) return null;
        if (value == null && type != YogExportScalar.UNIT)
            throw new IllegalArgumentException("Missing Result payload");
        try {
            return kind.cast(type.fromTagged(value));
        } catch (ClassCastException ex) {
            throw new IllegalArgumentException("Wrong Result payload type", ex);
        }
    }
}
