package dev.yog.script.collections.generic;

import dev.yog.script.collections.NullableStorage;
import java.util.ArrayDeque;
import java.util.Iterator;
import java.util.Objects;

/** Ring storage for Queue and Stack, including nullable elements without per-element boxing. */
final class DequeStorage<T> implements Iterable<T> {
    private final ArrayDeque<Object> items = new ArrayDeque<>();

    void addFirst(T value) {
        items.addFirst(NullableStorage.encode(value));
    }

    void addLast(T value) {
        items.addLast(NullableStorage.encode(value));
    }

    T removeFirst() {
        return NullableStorage.decode(items.removeFirst());
    }

    T getFirst() {
        return NullableStorage.decode(items.getFirst());
    }

    T pollFirst() {
        return NullableStorage.decode(items.pollFirst());
    }

    T peekFirst() {
        return NullableStorage.decode(items.peekFirst());
    }

    int size() {
        return items.size();
    }

    boolean isEmpty() {
        return items.isEmpty();
    }

    void clear() {
        items.clear();
    }

    boolean contains(T value) {
        for (Object encoded : items) {
            if (Objects.equals(value, NullableStorage.decode(encoded))) return true;
        }
        return false;
    }

    Object[] toArray() {
        Object[] result = items.toArray();
        for (int i = 0; i < result.length; i++) {
            result[i] = NullableStorage.decode(result[i]);
        }
        return result;
    }

    @Override
    public Iterator<T> iterator() {
        Iterator<Object> encoded = items.iterator();
        return new Iterator<>() {
            @Override
            public boolean hasNext() {
                return encoded.hasNext();
            }

            @Override
            public T next() {
                return NullableStorage.decode(encoded.next());
            }

            @Override
            public void remove() {
                encoded.remove();
            }
        };
    }
}
