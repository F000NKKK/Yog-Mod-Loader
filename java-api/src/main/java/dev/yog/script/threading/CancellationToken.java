package dev.yog.script.threading;

import dev.yog.script.Action;
import dev.yog.script.IDisposable;
import java.util.concurrent.CancellationException;

/** Yog Script's {@code System.Threading.CancellationToken}: whether work should stop. */
public final class CancellationToken {
    private static final CancellationToken NONE = new CancellationToken(null);
    static final IDisposable EMPTY_REGISTRATION = () -> {};

    private final CancellationTokenSource source;

    CancellationToken(CancellationTokenSource source) {
        this.source = source;
    }

    public static CancellationToken None() {
        return NONE;
    }

    public boolean IsCancellationRequested() {
        return source != null && source.IsCancellationRequested();
    }

    public boolean CanBeCanceled() {
        return source != null;
    }

    public IDisposable Register(Action callback) {
        return source == null ? EMPTY_REGISTRATION : source.register(callback);
    }

    public void ThrowIfCancellationRequested() {
        if (IsCancellationRequested()) {
            throw new CancellationException("the operation was cancelled");
        }
    }
}
