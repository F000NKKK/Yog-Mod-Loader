package dev.yog.script.threading.channels;

import dev.yog.script.collections.NullableStorage;
import dev.yog.script.collections.generic.IAsyncEnumerator;
import dev.yog.script.threading.CancellationToken;
import dev.yog.script.threading.tasks.Task1;
import java.util.concurrent.CancellationException;

/** One channel traversal. A readiness wait never reserves a queued item. */
final class ChannelEnumerator<T> implements IAsyncEnumerator<T> {
    private final Channel1<T> channel;
    private final CancellationToken token;
    private T current;

    ChannelEnumerator(Channel1<T> channel, CancellationToken token) {
        this.channel = channel;
        this.token = token;
    }

    @Override
    public T Current() {
        return current;
    }

    @Override
    public Task1<Boolean> MoveNextAsync() {
        Task1<Boolean> moved = new Task1<>();
        step(moved);
        return moved;
    }

    private void step(Task1<Boolean> moved) {
        for (;;) {
            final Object now;
            try {
                now = channel.pollStored(token);
            } catch (CancellationException cancelled) {
                moved.tryFail(cancelled);
                return;
            }
            if (now != null) {
                current = NullableStorage.decode(now);
                moved.finish(true);
                return;
            }
            Task1<Boolean> more = channel.waitToRead(token);
            if (!more.IsCompleted()) {
                more.onDoneUncaptured(() -> {
                    if (continueReading(moved, more)) {
                        step(moved);
                    }
                });
                return;
            }
            // A ready observation may have lost its item to another reader.
            if (!continueReading(moved, more)) {
                return;
            }
        }
    }

    private boolean continueReading(Task1<Boolean> moved, Task1<Boolean> more) {
        if (!more.IsCompletedSuccessfully()) {
            moved.tryFail(more.failureOf());
            return false;
        }
        if (token.IsCancellationRequested()) {
            moved.tryCancel();
            return false;
        }
        if (!more.Result()) {
            moved.finish(false);
            return false;
        }
        return true;
    }
}
