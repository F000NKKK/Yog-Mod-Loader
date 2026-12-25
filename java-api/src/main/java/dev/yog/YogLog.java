package dev.yog;

import dev.yog.script.TimeSpan;
import dev.yog.script.logging.LogLevel;
import org.slf4j.LoggerFactory;

/**
 * The game owns one asynchronous logging queue for Java host records and the
 * unchanged Rust mod logging macros. Producers never write to SLF4J directly.
 */
public final class YogLog {
    private YogLog() {}

    private static final int CAPACITY = positiveProperty("yog.log.capacity", 8192);
    private static final int BATCH_SIZE = Math.min(CAPACITY, positiveProperty("yog.log.batch", 64));
    private static final HostLogProvider LOG = new HostLogProvider(
        LoggerFactory.getLogger("Yog"), CAPACITY, BATCH_SIZE);

    static {
        // The shared Yog pool uses daemon threads. Drain accepted records at
        // process shutdown, but do not wait indefinitely on a failed target.
        Runtime.getRuntime().addShutdownHook(new Thread(
            () -> LOG.DisposeAsync().Wait(TimeSpan.FromSeconds(5)), "yog-log-shutdown"));
    }

    private static int positiveProperty(String key, int fallback) {
        int value = Integer.getInteger(key, fallback);
        return value > 0 ? value : fallback;
    }

    /** Native ABI severity: Info=0, Warn=1, Error=2 (or unknown). */
    public static void log(int level, String message) {
        switch (level) {
            case 0 -> info(message);
            case 1 -> warn(message);
            default -> error(message);
        }
    }

    public static void info(String message) {
        LOG.publish(LogLevel.Information, message, null);
    }

    public static void warn(String message) {
        LOG.publish(LogLevel.Warning, message, null);
    }

    public static void error(String message) {
        LOG.publish(LogLevel.Error, message, null);
    }

    public static void error(String message, Throwable cause) {
        LOG.publish(LogLevel.Error, message, cause);
    }
}
