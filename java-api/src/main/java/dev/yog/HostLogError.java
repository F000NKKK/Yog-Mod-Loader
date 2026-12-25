package dev.yog;

/** Retains a JVM exception across the common asynchronous log queue. */
final class HostLogError extends dev.yog.script.Error {
    private final Throwable cause;

    HostLogError(Throwable cause) {
        super(cause.toString());
        this.cause = cause;
    }

    Throwable cause() {
        return cause;
    }
}
