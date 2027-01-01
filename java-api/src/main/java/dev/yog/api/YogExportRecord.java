package dev.yog.api;

import dev.yog.data.YogFrame;
import java.lang.reflect.Constructor;
import java.lang.reflect.RecordComponent;
import java.util.Objects;

/** An ordered native Rust struct, using explicit wire types for its JVM record fields. */
public final class YogExportRecord implements YogExportType {
    private record Layout(RecordComponent[] fields, Constructor<?> constructor) {}

    private static final ClassValue<Layout> LAYOUTS = new ClassValue<>() {
        @Override protected Layout computeValue(Class<?> record) {
            RecordComponent[] fields = record.getRecordComponents();
            if (fields == null)
                throw new IllegalArgumentException("Not a JVM record: " + record.getName());
            Class<?>[] classes = new Class<?>[fields.length];
            for (int i = 0; i < fields.length; i++) {
                classes[i] = fields[i].getType();
                fields[i].getAccessor().setAccessible(true);
            }
            try {
                Constructor<?> constructor = record.getDeclaredConstructor(classes);
                constructor.setAccessible(true);
                return new Layout(fields, constructor);
            } catch (ReflectiveOperationException e) {
                throw new IllegalArgumentException("No canonical constructor for " + record.getName(), e);
            }
        }
    };

    private final Layout layout;
    private final YogExportType[] types;

    public YogExportRecord(Class<?> record, YogExportType... types) {
        this.layout = LAYOUTS.get(record);
        this.types = types.clone();
        if (layout.fields().length != types.length)
            throw new IllegalArgumentException("Export record fields do not match " + record.getName());
        for (YogExportType field : types) Objects.requireNonNull(field);
    }

    @Override public void pack(YogFrame.Packer out, Object value) {
        int at = out.begin();
        for (int i = 0; i < types.length; i++) types[i].pack(out, readField(value, i));
        out.end(at);
    }

    @Override public Object unpack(YogFrame.Unpacker in) {
        int end = in.begin();
        Object[] values = new Object[types.length];
        for (int i = 0; i < types.length; i++) {
            if (!in.more(end)) throw new IllegalArgumentException("Missing native export record field " + layout.fields()[i].getName());
            values[i] = types[i].unpack(in);
        }
        if (in.more(end)) throw new IllegalArgumentException("Unexpected native export record fields");
        in.leave(end);
        return construct(values);
    }

    Object readField(Object value, int i) {
        try {
            return layout.fields()[i].getAccessor().invoke(value);
        } catch (ReflectiveOperationException e) {
            throw new IllegalArgumentException("Cannot read export record " + layout.constructor().getDeclaringClass().getName(), e);
        }
    }

    Object construct(Object[] values) {
        try {
            return layout.constructor().newInstance(values);
        } catch (ReflectiveOperationException e) {
            throw new IllegalArgumentException("Cannot construct export record " + layout.constructor().getDeclaringClass().getName(), e);
        }
    }
}
