package dev.yog.script.collections.generic;

import java.util.ArrayDeque;
import java.util.Iterator;
import java.util.Objects;

/** Ring storage for Queue and Stack, including nullable elements without per-element boxing. */
final class DequeStorage<T> implements Iterable<T> {
    private static final Object NULL = new Object();
    private final ArrayDeque<Object> items = new ArrayDeque<>();

    void addFirst(T value) {
        items.addFirst(value == null ? NULL : value);
    }

    void addLast(T value) {
        items.addLast(value == null ? NULL : value);
    }

    T removeFirst() {
        return value(items.removeFirst());
    }

    T getFirst() {
        return value(items.getFirst());
    }

    T pollFirst() {
        return value(items.pollFirst());
    }

    T peekFirst() {
        return value(items.peekFirst());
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
            if (Objects.equals(value, value(encoded))) return true;
        }
        return false;
    }

    Object[] toArray() {
        Object[] result = items.toArray();
        for (int i = 0; i < result.length; i++) {
            if (result[i] == NULL) result[i] = null;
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
                return value(encoded.next());
            }

            @Override
            public void remove() {
                encoded.remove();
            }
        };
    }

    // Only T values or the private null sentinel can enter this deque.
    @SuppressWarnings("unchecked")
    private T value(Object encoded) {
        return encoded == NULL ? null : (T) encoded;
    }
}
