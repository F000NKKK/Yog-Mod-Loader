package dev.yog.script.threading.tasks;

/** Yog Script's {@code Task<TResult>}: a task that finishes with a result. */
public class Task1<TResult> extends Task {
    private volatile TResult result;

    /** Its result, waited for as {@link #Wait()} does (on a side's thread, pumping it). */
    public TResult Result() {
        waitDone();
        check();
        return result;
    }

    /** Its {@code new GetAwaiter()} (named after its type: it hides {@code Task}'s). */
    public TaskAwaiter1<TResult> Task$GetAwaiter() {
        return new TaskAwaiter1<>(this);
    }

    /** Its {@code new ConfigureAwait} (named after its type: it hides {@code Task}'s). */
    public Task1<TResult> Task$ConfigureAwait(boolean continueOnCapturedContext) {
        return continueOnCapturedContext ? this : new Uncaptured<>(this);
    }

    /**
     * Runtime-only result adaptation. The new result cannot complete until
     * this predecessor settles, and a conversion failure faults the result
     * rather than escaping its completion observer.
     */
    public <TNext> Task1<TNext> mapUncaptured(
            java.util.function.Function<? super TResult, ? extends TNext> convert) {
        Task1<TNext> mapped = new Task1<>();
        ActivationDependency.forwardNew(mapped, this);
        onDoneUncaptured(() -> {
            Throwable failure = failureOf();
            if (failure != null) {
                mapped.fail(failure);
                return;
            }
            final TNext value;
            try {
                value = convert.apply(Result());
            } catch (RuntimeException | java.lang.Error error) {
                mapped.fail(error);
                return;
            }
            mapped.finish(value);
        });
        return mapped;
    }

    /** It done with {@code value}. */
    public void finish(TResult value) {
        settle(DONE, null, () -> result = value);
    }

    /** It done with {@code value}, unless it's settled already: whether this settled it. */
    public boolean tryFinish(TResult value) {
        return settle(DONE, null, () -> result = value);
    }
}
