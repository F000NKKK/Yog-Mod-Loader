package dev.yog.script.threading.channels;

import dev.yog.script.TypedObject;
import dev.yog.script.collections.generic.IAsyncEnumerable;
import dev.yog.script.threading.CancellationToken;
import dev.yog.script.threading.tasks.Task;
import dev.yog.script.threading.tasks.Task1;
import java.util.Objects;

/** Yog Script's {@code ChannelReader<T>}: a channel's reading end. */
public final class ChannelReader<T> extends TypedObject {
    private final Channel1<T> of;

    ChannelReader(Channel1<T> of) {
        this.of = of;
    }

    public T TryRead() {
        return of.tryRead();
    }

    public Task1<Boolean> WaitToReadAsync() {
        return of.waitToRead();
    }

    public Task1<Boolean> WaitToReadAsync(CancellationToken token) {
        return of.waitToRead(Objects.requireNonNull(token));
    }

    /** The next item is admitted once, in the channel's request order. */
    public Task1<T> ReadAsync() {
        return ReadAsync(CancellationToken.None());
    }

    public Task1<T> ReadAsync(CancellationToken token) {
        return of.readAsync(Objects.requireNonNull(token));
    }

    public T Read() {
        return ReadAsync().Result();
    }

    public IAsyncEnumerable<T> ReadAllAsync() {
        return ReadAllAsync(CancellationToken.None());
    }

    public IAsyncEnumerable<T> ReadAllAsync(CancellationToken token) {
        Objects.requireNonNull(token);
        return () -> new ChannelEnumerator<>(of, token);
    }

    public Task Completion() {
        return of.completion();
    }

    public int Count() {
        return of.count();
    }
}
