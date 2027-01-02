package dev.yog.script.collections.concurrent;

import dev.yog.script.TypedObject;
import dev.yog.script.collections.NullableStorage;
import java.util.concurrent.ConcurrentLinkedQueue;

/** Yog Script's {@code ConcurrentQueue<T>}: added to and taken from by many threads at once. */
public final class ConcurrentQueue<T> extends TypedObject {
    private final ConcurrentLinkedQueue<Object> items = new ConcurrentLinkedQueue<>();

    public ConcurrentQueue() {}

    public void Enqueue(T item) {
        items.add(NullableStorage.encode(item));
    }

    public T TryDequeue() {
        return NullableStorage.decode(items.poll());
    }

    public T TryPeek() {
        return NullableStorage.decode(items.peek());
    }

    public int Count() {
        return items.size();
    }

    public boolean IsEmpty() {
        return items.isEmpty();
    }
}
