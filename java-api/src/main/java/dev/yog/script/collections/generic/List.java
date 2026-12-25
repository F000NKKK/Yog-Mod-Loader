package dev.yog.script.collections.generic;

import java.util.AbstractList;
import java.util.ArrayList;
import java.util.RandomAccess;

/**
 * Items in order, as many as are added: Yog Script's {@code List<T>}.
 * Also a {@link java.util.List} over the items it holds — its own, or a
 * Java list it's a view of ({@link #view}, Yog's values' lists, not copied).
 */
public class List<T> extends AbstractList<T> implements IList<T>, IReadOnlyList<T>, RandomAccess, dev.yog.script.Typed {
    /** The type arguments it was made with ({@code GetType()}'s), when they were known. */
    private dev.yog.script.Type[] $types;

    @Override
    public dev.yog.script.Type[] $types() {
        return $types;
    }

    @Override
    public void $types(dev.yog.script.Type[] arguments) {
        this.$types = arguments;
    }

    private final java.util.List<T> items;

    public List() {
        this(new ArrayList<>());
    }

    public List(IEnumerable<T> collection) {
        this();
        for (T item : collection) {
            items.add(item);
        }
    }

    private List(java.util.List<T> items) {
        this.items = items;
    }

    /** {@code items} as a Yog Script list: changes go through to it. */
    public static <T> List<T> view(java.util.List<T> items) {
        return items instanceof List<T> list ? list : new List<>(items);
    }

    // Java's list.

    @Override
    public T get(int index) {
        return items.get(index);
    }

    @Override
    public T set(int index, T value) {
        return items.set(index, value);
    }

    @Override
    public void add(int index, T value) {
        items.add(index, value);
    }

    @Override
    public T remove(int index) {
        return items.remove(index);
    }

    @Override
    public int size() {
        return items.size();
    }

    // Yog Script's.

    @Override
    public IEnumerator<T> GetEnumerator() {
        return Enumerators.of(this::iterator);
    }

    @Override
    public int Count() {
        return items.size();
    }

    @Override
    public boolean IsReadOnly() {
        return false;
    }

    @Override
    public T get_Item(int index) {
        return items.get(index);
    }

    @Override
    public void set_Item(int index, T value) {
        items.set(index, value);
    }

    @Override
    public void Add(T item) {
        items.add(item);
    }

    public void AddRange(IEnumerable<T> collection) {
        for (T item : collection) {
            items.add(item);
        }
    }

    @Override
    public void Clear() {
        items.clear();
    }

    @Override
    public boolean Contains(T item) {
        return items.contains(item);
    }

    @Override
    public boolean Remove(T item) {
        return items.remove(item);
    }

    @Override
    public int IndexOf(T item) {
        return items.indexOf(item);
    }

    @Override
    public void Insert(int index, T item) {
        items.add(index, item);
    }

    public void InsertRange(int index, IEnumerable<T> collection) {
        int at = index;
        for (T item : collection) {
            items.add(at++, item);
        }
    }

    @Override
    public void RemoveAt(int index) {
        items.remove(index);
    }

    public void RemoveRange(int index, int count) {
        items.subList(index, index + count).clear();
    }

    public int RemoveAll(dev.yog.script.Predicate<T> match) {
        int before = items.size();
        items.removeIf(match::Invoke);
        return before - items.size();
    }

    public T Find(dev.yog.script.Predicate<T> match) {
        for (T item : items) {
            if (match.Invoke(item)) {
                return item;
            }
        }
        return null;
    }

    public List<T> FindAll(dev.yog.script.Predicate<T> match) {
        List<T> found = new List<>();
        for (T item : items) {
            if (match.Invoke(item)) {
                found.Add(item);
            }
        }
        return found;
    }

    public int FindIndex(dev.yog.script.Predicate<T> match) {
        for (int i = 0; i < items.size(); i++) {
            if (match.Invoke(items.get(i))) {
                return i;
            }
        }
        return -1;
    }

    public boolean Exists(dev.yog.script.Predicate<T> match) {
        return FindIndex(match) >= 0;
    }

    public boolean TrueForAll(dev.yog.script.Predicate<T> match) {
        for (T item : items) {
            if (!match.Invoke(item)) {
                return false;
            }
        }
        return true;
    }

    public void ForEach(dev.yog.script.Action1<T> action) {
        for (T item : items) {
            action.Invoke(item);
        }
    }

    public List<T> GetRange(int index, int count) {
        return new List<>(new ArrayList<>(items.subList(index, index + count)));
    }

    /** Its items in a new array of objects (made the type wanted where it's handed on, `Array.Of`). */
    public Object[] ToArray() {
        return items.toArray();
    }

    /** Internal typed materialization for checked generated List.ToArray calls.
     * Only the exact built-in List and its ordinary ArrayList backing have no
     * observable override/view reads. Other implementations retain the old
     * virtual ToArray then Array.Of conversion verbatim. */
    public static <A> A copyArray(List<?> source, Class<A> type) {
        if (source == null || source.getClass() != List.class || source.items.getClass() != ArrayList.class) {
            return dev.yog.script.host.Array.Of(source.ToArray(), type);
        }
        if (type == Object[].class) {
            return type.cast(source.ToArray());
        }
        int size = source.items.size();
        Object result = java.lang.reflect.Array.newInstance(type.getComponentType(), size);
        if (result instanceof Object[] references) {
            try {
                return type.cast(source.items.toArray(references));
            } catch (ArrayStoreException wrongType) {
                // A raw Java caller can defeat the checked generic surface.
                // Array.Of's conversion reports IllegalArgumentException,
                // not ArrayStoreException. Preserve that existing behavior.
                return dev.yog.script.host.Array.Of(source.ToArray(), type);
            }
        }
        copyPrimitive(source.items, result, size);
        return type.cast(result);
    }

    /** Exact wrappers take ordinary stores; uncommon raw Java numeric
     * conversions and null/type errors use the original reflection rules. */
    private static void copyPrimitive(java.util.List<?> items, Object result, int size) {
        if (result instanceof int[] values) {
            for (int i = 0; i < size; i++) {
                Object value = items.get(i);
                if (value instanceof Integer number) values[i] = number;
                else java.lang.reflect.Array.set(values, i, value);
            }
        } else if (result instanceof long[] values) {
            for (int i = 0; i < size; i++) {
                Object value = items.get(i);
                if (value instanceof Long number) values[i] = number;
                else java.lang.reflect.Array.set(values, i, value);
            }
        } else if (result instanceof float[] values) {
            for (int i = 0; i < size; i++) {
                Object value = items.get(i);
                if (value instanceof Float number) values[i] = number;
                else java.lang.reflect.Array.set(values, i, value);
            }
        } else if (result instanceof double[] values) {
            for (int i = 0; i < size; i++) {
                Object value = items.get(i);
                if (value instanceof Double number) values[i] = number;
                else java.lang.reflect.Array.set(values, i, value);
            }
        } else if (result instanceof boolean[] values) {
            for (int i = 0; i < size; i++) {
                Object value = items.get(i);
                if (value instanceof Boolean flag) values[i] = flag;
                else java.lang.reflect.Array.set(values, i, value);
            }
        } else {
            for (int i = 0; i < size; i++) java.lang.reflect.Array.set(result, i, items.get(i));
        }
    }

    public void Reverse() {
        java.util.Collections.reverse(items);
    }

    public void Sort() {
        items.sort(Order.natural());
    }

    public void Sort(dev.yog.script.Comparison<T> comparison) {
        items.sort(comparison::Invoke);
    }
}
