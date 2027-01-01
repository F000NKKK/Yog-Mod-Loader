package dev.yog.script;

/**
 * Compiler-internal representation of a Yog Script value struct.
 * Erasure must not turn a closed generic value argument into a shared mutable
 * reference. Reference classes do not implement this contract.
 */
public interface ValueStorage extends Cloneable {
    Object copy();

    @SuppressWarnings("unchecked")
    static <T> T copy(T value) {
        return value instanceof ValueStorage storage ? (T) storage.copy() : value;
    }
}
