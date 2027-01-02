package dev.yog.data;

import java.util.List;
import java.util.Objects;

/** A homogeneous game-data list retains its declared kind even when empty. */
public record DataList(DataKind kind, List<DataValue> values) {
    public DataList {
        Objects.requireNonNull(kind);
        values = List.copyOf(values);
        if (values.stream().anyMatch(value -> value.kind() != kind)) {
            throw new IllegalArgumentException("Heterogeneous data list");
        }
    }
}
