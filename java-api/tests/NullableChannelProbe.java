import dev.yog.script.threading.CancellationTokenSource;
import dev.yog.script.threading.channels.BoundedChannelFullMode;
import dev.yog.script.threading.channels.Channel;
import java.util.Objects;

/** Null is a value, not an empty queue, including direct asynchronous handoff. */
public final class NullableChannelProbe {
    public static void main(String[] args) throws InterruptedException {
        buffered();
        direct();
        bounded();
        dropping();
        cancellation();
        concurrent();
        System.out.println("PASS: nullable channel admission, iteration, four full modes, cancellation and 16,384 handoffs");
    }

    private static void buffered() {
        var channel = Channel.<String>CreateUnbounded();
        var reader = channel.Reader();
        var writer = channel.Writer();
        check(writer.TryWrite(null));
        check(reader.WaitToReadAsync().Result() && reader.Count() == 1);
        check(reader.ReadAsync().Result() == null && reader.Count() == 0);
        writer.Write(null);
        check(reader.TryRead() == null && reader.Count() == 0);
        writer.Write(null);
        writer.Write("next");
        writer.Write(null);
        writer.Complete();
        check(!reader.Completion().IsCompleted());
        var cursor = reader.ReadAllAsync().GetAsyncEnumerator();
        check(cursor.MoveNextAsync().Result() && cursor.Current() == null);
        check(cursor.MoveNextAsync().Result() && "next".equals(cursor.Current()));
        check(cursor.MoveNextAsync().Result() && cursor.Current() == null);
        check(!cursor.MoveNextAsync().Result());
        check(reader.Completion().IsCompletedSuccessfully());
    }

    private static void direct() {
        var channel = Channel.<Object>CreateUnbounded();
        var reader = channel.Reader();
        var writer = channel.Writer();
        Object marker = new Object();
        var first = reader.ReadAsync();
        var second = reader.ReadAsync();
        check(!first.IsCompleted() && !second.IsCompleted());
        check(writer.TryWrite(null) && first.IsCompletedSuccessfully());
        check(first.Result() == null && !second.IsCompleted());
        writer.WriteAsync(marker).Wait();
        check(second.Result() == marker && reader.Count() == 0);
        var cursor = reader.ReadAllAsync().GetAsyncEnumerator();
        var advance = cursor.MoveNextAsync();
        check(!advance.IsCompleted());
        writer.Write(null);
        check(advance.Result() && cursor.Current() == null);
        writer.Complete();
        check(!cursor.MoveNextAsync().Result());
    }

    private static void bounded() {
        var channel = Channel.<String>CreateBounded(1);
        var reader = channel.Reader();
        var writer = channel.Writer();
        writer.Write("first");
        var waiting = writer.WriteAsync(null);
        check(!waiting.IsCompleted());
        check("first".equals(reader.ReadAsync().Result()) && waiting.IsCompletedSuccessfully());
        check(reader.Count() == 1);
        writer.Complete();
        check(!reader.Completion().IsCompleted());
        check(reader.ReadAsync().Result() == null);
        check(reader.Completion().IsCompletedSuccessfully());
    }

    private static void dropping() {
        drop(BoundedChannelFullMode.DropWrite, "old", null);
        drop(BoundedChannelFullMode.DropOldest, null, "new");
        drop(BoundedChannelFullMode.DropNewest, "old", "new");
    }

    private static void drop(BoundedChannelFullMode mode, String first, String second) {
        var channel = Channel.<String>CreateBounded(2, mode);
        var writer = channel.Writer();
        var reader = channel.Reader();
        writer.Write("old");
        writer.Write(null);
        writer.Write("new");
        writer.Complete();
        check(Objects.equals(reader.ReadAsync().Result(), first));
        check(Objects.equals(reader.ReadAsync().Result(), second));
        check(reader.Completion().IsCompletedSuccessfully());
    }

    private static void cancellation() {
        var channel = Channel.<String>CreateBounded(1);
        var writer = channel.Writer();
        var reader = channel.Reader();
        var source = new CancellationTokenSource();
        var waitingRead = reader.ReadAsync(source.Token());
        source.Cancel();
        check(waitingRead.IsCanceled());
        writer.Write(null);
        check(reader.Count() == 1);
        var writeSource = new CancellationTokenSource();
        var waitingWrite = writer.WriteAsync(null, writeSource.Token());
        writeSource.Cancel();
        check(waitingWrite.IsCanceled());
        check(reader.ReadAsync().Result() == null && reader.Count() == 0);
        writer.Complete();
        check(reader.Completion().IsCompletedSuccessfully());
        source.Dispose();
        writeSource.Dispose();
    }

    private static void concurrent() throws InterruptedException {
        var channel = Channel.<Integer>CreateBounded(7);
        var failure = new java.util.concurrent.atomic.AtomicReference<Throwable>();
        int size = 16_384;
        Thread producer = new Thread(() -> {
            try {
                for (int i = 0; i < size; i++) channel.Writer().WriteAsync(i % 3 == 0 ? null : i).Wait();
                channel.Writer().Complete();
            } catch (Throwable error) {
                failure.set(error);
                channel.Writer().Complete();
            }
        });
        producer.start();
        try {
            var cursor = channel.Reader().ReadAllAsync().GetAsyncEnumerator();
            for (int i = 0; i < size; i++) {
                check(cursor.MoveNextAsync().Result());
                check(Objects.equals(cursor.Current(), i % 3 == 0 ? null : i));
            }
            check(!cursor.MoveNextAsync().Result());
        } catch (Throwable error) {
            channel.Writer().Complete();
            throw error;
        } finally {
            producer.join();
        }
        check(failure.get() == null && channel.Reader().Completion().IsCompletedSuccessfully());
    }

    private static void check(boolean condition) {
        if (!condition) throw new AssertionError("nullable channel contract");
    }
}
