package dev.yog.script;

/**
 * Compiler-internal representation of a Yog Script value struct.
 * Erasure must not turn a closed generic value argument into a shared mutable
 * reference. Reference classes do not implement this contract.
 */
public interface ValueStorage extends Cloneable {
    Object copy();

    /** Fill newly allocated value storage without aliasing mutable instances. */
    static <T extends ValueStorage> T[] initializeArray(T[] array, java.util.function.Supplier<T> zero) {
        java.util.Arrays.setAll(array, i -> zero.get());
        return array;
    }

    @SuppressWarnings("unchecked")
    static <T> T copy(T value) {
        return value instanceof ValueStorage storage ? (T) storage.copy() : value;
    }
}
