package dev.yog.script;

import dev.yog.script.collections.generic.List;

/** Ownership exchange for reflection; direct checked source calls require no Ref cell. */
public final class Memory {
    private Memory() {}

    public static <T> List<T> Replace(Ref<List<T>> place, List<T> replacement) {
        List<T> previous = place.value;
        place.value = replacement;
        return previous;
    }
}
