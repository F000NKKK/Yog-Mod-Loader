package dev.yog.api;

import dev.yog.YogBus;
import dev.yog.YogMessage;
import dev.yog.data.YogFrame;
import dev.yog.script.Result;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Calls the native Rust export ABI, whose one argument is carried directly
 * rather than wrapped in a record. The scalar signature tells us what the
 * boxed Java values cannot: signedness and original width.
 */
public final class YogExportCalls {
    private YogExportCalls() {}

    private static final ConcurrentHashMap<String, Integer> ADDRESSES = new ConcurrentHashMap<>();

    public static <T> T call(String address, YogExportScalar[] parameters, Object[] values,
                             YogExportScalar reply, Class<T> result) {
        return call(address, (YogExportType[]) parameters, values, reply, result);
    }

    public static <T> T call(String address, YogExportType[] parameters, Object[] values,
                             YogExportType reply, Class<T> result) {
        return result.cast(readReply(callFrame(address, parameters, values), reply));
    }

    /** A typed Result does not require an unchecked Java generic cast. */
    public static <T, E> Result<T, E> call(String address, YogExportType[] parameters,
                                             Object[] values, YogExportResult<T, E> reply) {
        YogFrame.Unpacker in = callFrame(address, parameters, values);
        Result<T, E> value = reply.unpack(in);
        in.finish();
        return value;
    }

    private static YogFrame.Unpacker callFrame(String address, YogExportType[] parameters, Object[] values) {
        int at = ADDRESSES.computeIfAbsent(address, YogBus::resolve);
        YogFrame.Packer payload = YogFrame.Packer.take();
        try {
            packRequest(payload, parameters, values);
        } catch (RuntimeException | Error failure) {
            payload.release();
            throw failure;
        }
        YogMessage message = YogBus.call(at, payload);
        if (!message.ok() || message.isEmpty()) {
            throw new IllegalStateException("Native export " + address + " returned status " + message.status());
        }
        return message.frame();
    }

    static void packRequest(YogFrame.Packer out, YogExportType[] parameters, Object[] values) {
        if (parameters.length != values.length) throw new IllegalArgumentException("Export argument count mismatch");
        if (parameters.length == 1) {
            parameters[0].pack(out, values[0]);
            return;
        }
        int record = out.begin();
        for (int i = 0; i < parameters.length; i++) parameters[i].pack(out, values[i]);
        out.end(record);
    }

    static Object readReply(YogFrame.Unpacker in, YogExportType reply) {
        Object value = reply.unpack(in);
        in.finish();
        return value;
    }
}
