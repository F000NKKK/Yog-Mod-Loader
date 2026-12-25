package dev.yog;

import dev.yog.script.Error;
import dev.yog.script.Func3;
import dev.yog.script.Type;
import dev.yog.script.logging.EventId;
import dev.yog.script.logging.ILogger;
import dev.yog.script.logging.LogLevel;
import dev.yog.script.logging.QueuedEntry;
import dev.yog.script.logging.QueuedLoggerProvider;
import dev.yog.script.threading.tasks.Task;
import org.slf4j.Logger;

/** One game-owned asynchronous target for Java hosts and native mod records. */
final class HostLogProvider extends QueuedLoggerProvider {
    private static final Type MESSAGE_TYPE = Type.Of(dev.yog.script.host.String.class);
    private static final EventId HOST_EVENT = new EventId(0, null);
    private static final Func3<String, Error, String> MESSAGE = (message, error) -> message;

    private final Logger target;
    private final ILogger logger;

    HostLogProvider(Logger target, int capacity, int batchSize) {
        super(capacity, batchSize);
        this.target = target;
        this.logger = CreateLogger("Yog");
    }

    void publish(LogLevel level, String message, Throwable cause) {
        if (!logger.IsEnabled(level)) {
            return;
        }
        Error error = cause == null ? null : new HostLogError(cause);
        logger.Log(MESSAGE_TYPE, level, HOST_EVENT, message, error, MESSAGE);
    }

    @Override
    protected boolean Enabled(LogLevel level) {
        if (level.equals(LogLevel.Trace)) return target.isTraceEnabled();
        if (level.equals(LogLevel.Debug)) return target.isDebugEnabled();
        if (level.equals(LogLevel.Information)) return target.isInfoEnabled();
        if (level.equals(LogLevel.Warning)) return target.isWarnEnabled();
        if (level.equals(LogLevel.Error) || level.equals(LogLevel.Critical)) return target.isErrorEnabled();
        return false;
    }

    @Override
    protected Task WriteAsync(QueuedEntry entry) {
        Throwable cause = entry.Error() instanceof HostLogError error ? error.cause() : null;
        switch ((int) entry.Level().value()) {
            case 0 -> target.trace(entry.Message(), cause);
            case 1 -> target.debug(entry.Message(), cause);
            case 2 -> target.info(entry.Message(), cause);
            case 3 -> target.warn(entry.Message(), cause);
            case 4, 5 -> target.error(entry.Message(), cause);
            default -> { }
        }
        return Task.CompletedTask();
    }
}
