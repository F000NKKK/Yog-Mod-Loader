package dev.yog.script.host;

import dev.yog.script.Action1;
import dev.yog.script.Comparison;
import dev.yog.script.Converter;
import dev.yog.script.Predicate;
import dev.yog.script.collections.generic.ArrayView;
import dev.yog.script.collections.generic.Order;

/**
 * Yog Script's {@code System.Array}: every array's members (given the
 * value and its rank: Java can't tell {@code T[,]} from {@code T[][]}),
 * and its statics, one of each for Java's primitive arrays and one for
 * any other. What changes an array (taken {@code ref}) gives it back, the
 * caller's place taking it ({@code xs = Array.Sort(xs)}).
 */
public final class Array {
    private Array() {}

    /** Internal bounds check for checked generated LINQ windows. A logical
     * index is resolved in constant time without materializing the window. */
    public static int checkedWindowIndex(int start, int length, boolean reversed, int index) {
        if (index < 0 || index >= length) {
            throw new IllegalStateException("the sequence has no items");
        }
        return reversed ? start + length - 1 - index : start + index;
    }

    /** Internal nullable lookup on an established primitive window. Box
     * only an actual result; neither an absent index nor a skipped value
     * is boxed. Direction and the original float payload are preserved. */
    private static int windowIndexOrMissing(int start, int length, boolean reversed, int index) {
        return index < 0 || index >= length ? -1 : (reversed ? start + length - 1 - index : start + index);
    }

    public static java.lang.Integer windowElementOrDefault(int[] array, int start, int length, boolean reversed, int index) {
        int at = windowIndexOrMissing(start, length, reversed, index);
        return at < 0 ? null : array[at];
    }

    public static java.lang.Long windowElementOrDefault(long[] array, int start, int length, boolean reversed, int index) {
        int at = windowIndexOrMissing(start, length, reversed, index);
        return at < 0 ? null : array[at];
    }

    public static java.lang.Float windowElementOrDefault(float[] array, int start, int length, boolean reversed, int index) {
        int at = windowIndexOrMissing(start, length, reversed, index);
        return at < 0 ? null : array[at];
    }

    public static java.lang.Double windowElementOrDefault(double[] array, int start, int length, boolean reversed, int index) {
        int at = windowIndexOrMissing(start, length, reversed, index);
        return at < 0 ? null : array[at];
    }

    public static java.lang.Boolean windowElementOrDefault(boolean[] array, int start, int length, boolean reversed, int index) {
        int at = windowIndexOrMissing(start, length, reversed, index);
        return at < 0 ? null : array[at];
    }

    /** Membership of a checked primitive window. Direction cannot affect
     * equality or callbacks (the window has none). Floating membership
     * uses boxed collection equality: one NaN class, distinct zero bits. */
    public static boolean windowContains(int[] array, int start, int length, int value) {
        for (int i = start, end = start + length; i < end; i++) {
            if (array[i] == value) return true;
        }
        return false;
    }

    public static boolean windowContains(long[] array, int start, int length, long value) {
        for (int i = start, end = start + length; i < end; i++) {
            if (array[i] == value) return true;
        }
        return false;
    }

    public static boolean windowContains(boolean[] array, int start, int length, boolean value) {
        for (int i = start, end = start + length; i < end; i++) {
            if (array[i] == value) return true;
        }
        return false;
    }

    public static boolean windowContains(float[] array, int start, int length, float value) {
        if (java.lang.Float.isNaN(value)) {
            for (int i = start, end = start + length; i < end; i++) {
                if (java.lang.Float.isNaN(array[i])) return true;
            }
        } else {
            int bits = java.lang.Float.floatToRawIntBits(value);
            for (int i = start, end = start + length; i < end; i++) {
                if (java.lang.Float.floatToRawIntBits(array[i]) == bits) return true;
            }
        }
        return false;
    }

    public static boolean windowContains(double[] array, int start, int length, double value) {
        if (java.lang.Double.isNaN(value)) {
            for (int i = start, end = start + length; i < end; i++) {
                if (java.lang.Double.isNaN(array[i])) return true;
            }
        } else {
            long bits = java.lang.Double.doubleToRawLongBits(value);
            for (int i = start, end = start + length; i < end; i++) {
                if (java.lang.Double.doubleToRawLongBits(array[i]) == bits) return true;
            }
        }
        return false;
    }

    public static boolean streamContains(java.util.stream.IntStream stream, int value) {
        return stream.anyMatch(item -> item == value);
    }

    public static boolean streamContains(java.util.stream.LongStream stream, long value) {
        return stream.anyMatch(item -> item == value);
    }

    public static boolean streamContains(java.util.stream.DoubleStream stream, double value) {
        long bits = java.lang.Double.doubleToLongBits(value);
        return stream.anyMatch(item -> java.lang.Double.doubleToLongBits(item) == bits);
    }

    /** A nullable Single still faults when a second item exists. */
    public static int singleWindowIndexOrMissing(int length) {
        if (length > 1) {
            throw new IllegalStateException("the sequence has more than one item");
        }
        return length == 1 ? 0 : -1;
    }

    /** Box only the result of a primitive terminal, not the traversed items. */
    public static java.lang.Integer optionalValue(java.util.OptionalInt value) {
        return value.isPresent() ? value.getAsInt() : null;
    }

    public static java.lang.Long optionalValue(java.util.OptionalLong value) {
        return value.isPresent() ? value.getAsLong() : null;
    }

    public static java.lang.Double optionalValue(java.util.OptionalDouble value) {
        return value.isPresent() ? value.getAsDouble() : null;
    }

    /** Internal primitive encounter-order stream for checked generated LINQ
     * windows. No reversed array, interface view or boxed element is made.
     * The range is checked before constructing the stream, as Arrays.stream. */
    public static java.util.stream.IntStream reverseStream(int[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        return java.util.stream.IntStream.range(0, to - from).map(i -> array[to - 1 - i]);
    }

    public static java.util.stream.LongStream reverseStream(long[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        return java.util.stream.IntStream.range(0, to - from).mapToLong(i -> array[to - 1 - i]);
    }

    public static java.util.stream.DoubleStream reverseStream(double[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        return java.util.stream.IntStream.range(0, to - from).mapToDouble(i -> array[to - 1 - i]);
    }

    /** A detached, reversed primitive window. Allocate the exact destination
     * only, preserving raw float/double payloads through primitive copies. */
    public static int[] reverseCopy(int[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        int[] result = new int[to - from];
        for (int i = 0; i < result.length; i++) {
            result[i] = array[to - 1 - i];
        }
        return result;
    }

    public static long[] reverseCopy(long[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        long[] result = new long[to - from];
        for (int i = 0; i < result.length; i++) {
            result[i] = array[to - 1 - i];
        }
        return result;
    }

    public static float[] reverseCopy(float[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        float[] result = new float[to - from];
        for (int i = 0; i < result.length; i++) {
            result[i] = array[to - 1 - i];
        }
        return result;
    }

    public static double[] reverseCopy(double[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        double[] result = new double[to - from];
        for (int i = 0; i < result.length; i++) {
            result[i] = array[to - 1 - i];
        }
        return result;
    }

    public static boolean[] reverseCopy(boolean[] array, int from, int to) {
        java.util.Objects.checkFromToIndex(from, to, array.length);
        boolean[] result = new boolean[to - from];
        for (int i = 0; i < result.length; i++) {
            result[i] = array[to - 1 - i];
        }
        return result;
    }

    // Members.

    public static int Length(java.lang.Object array, int rank) {
        int length = 1;
        for (int dimension = 0; dimension < rank; dimension++) {
            length *= GetLength(array, rank, dimension);
        }
        return length;
    }

    public static long LongLength(java.lang.Object array, int rank) {
        return Length(array, rank);
    }

    public static int Rank(java.lang.Object array, int rank) {
        return rank;
    }

    /** How many items dimension {@code dimension} holds: its first row's, down to it. */
    public static int GetLength(java.lang.Object array, int rank, int dimension) {
        if (dimension < 0 || dimension >= rank) {
            throw new IndexOutOfBoundsException("dimension " + dimension + " of an array of rank " + rank);
        }
        java.lang.Object row = array;
        for (int d = 0; d < dimension; d++) {
            if (java.lang.reflect.Array.getLength(row) == 0) {
                return 0;
            }
            row = java.lang.reflect.Array.get(row, 0);
        }
        return java.lang.reflect.Array.getLength(row);
    }

    // What generic code gave as an array of the type wanted.

    /** {@code items} (any array) as an array of {@code type} ({@code int[].class}): itself when it is one. */
    public static <A> A Of(java.lang.Object items, Class<A> type) {
        if (type.isInstance(items)) {
            return type.cast(items);
        }
        int length = java.lang.reflect.Array.getLength(items);
        java.lang.Object made = java.lang.reflect.Array.newInstance(type.getComponentType(), length);
        for (int i = 0; i < length; i++) {
            java.lang.reflect.Array.set(made, i, java.lang.reflect.Array.get(items, i));
        }
        return type.cast(made);
    }

    public static java.lang.Object[] Empty() {
        return new java.lang.Object[0];
    }

    // An array as its interfaces.
    public static ArrayView<java.lang.Integer> AsList(int[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Long> AsList(long[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Short> AsList(short[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Byte> AsList(byte[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Character> AsList(char[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Float> AsList(float[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Double> AsList(double[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static ArrayView<java.lang.Boolean> AsList(boolean[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }
    public static <T> ArrayView<T> AsList(T[] array) {
        return new ArrayView<>(array.length, i -> array[i], (i, v) -> array[i] = v);
    }

    // Sorted, searched.
    public static int[] Sort(int[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static int[] Sort(int[] array, Comparison<java.lang.Integer> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static long[] Sort(long[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static long[] Sort(long[] array, Comparison<java.lang.Long> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static short[] Sort(short[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static short[] Sort(short[] array, Comparison<java.lang.Short> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static byte[] Sort(byte[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static byte[] Sort(byte[] array, Comparison<java.lang.Byte> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static char[] Sort(char[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static char[] Sort(char[] array, Comparison<java.lang.Character> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static float[] Sort(float[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static float[] Sort(float[] array, Comparison<java.lang.Float> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static double[] Sort(double[] array) {
        java.util.Arrays.sort(array);
        return array;
    }
    public static double[] Sort(double[] array, Comparison<java.lang.Double> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static boolean[] Sort(boolean[] array) {
        int falses = 0;
        for (boolean v : array) {
            falses += v ? 0 : 1;
        }
        java.util.Arrays.fill(array, 0, falses, false);
        java.util.Arrays.fill(array, falses, array.length, true);
        return array;
    }
    public static boolean[] Sort(boolean[] array, Comparison<java.lang.Boolean> comparison) {
        AsList(array).Sort(comparison);
        return array;
    }
    public static <T> T[] Sort(T[] array) {
        java.util.Arrays.sort(array, Order.natural());
        return array;
    }

    public static <T> T[] Sort(T[] array, Comparison<T> comparison) {
        java.util.Arrays.sort(array, comparison::Invoke);
        return array;
    }
    public static int IndexOf(int[] array, int value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(int[] array, int value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(int[] array, int value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(long[] array, long value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(long[] array, long value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(long[] array, long value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(short[] array, short value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(short[] array, short value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(short[] array, short value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(byte[] array, byte value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(byte[] array, byte value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(byte[] array, byte value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(char[] array, char value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(char[] array, char value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(char[] array, char value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(float[] array, float value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(float[] array, float value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(float[] array, float value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(double[] array, double value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(double[] array, double value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(double[] array, double value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static int IndexOf(boolean[] array, boolean value) {
        return AsList(array).IndexOf(value);
    }

    public static int LastIndexOf(boolean[] array, boolean value) {
        return AsList(array).LastIndexOf(value);
    }

    public static int BinarySearch(boolean[] array, boolean value) {
        return ArrayView.binarySearch(AsList(array), value, Order.natural());
    }
    public static <T> int IndexOf(T[] array, T value) {
        return AsList(array).IndexOf(value);
    }

    public static <T> int LastIndexOf(T[] array, T value) {
        return AsList(array).LastIndexOf(value);
    }

    public static <T> int BinarySearch(T[] array, T value) {
        return java.util.Arrays.binarySearch(array, value, Order.natural());
    }

    // Changed.
    public static int[] Reverse(int[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static int[] Fill(int[] array, int value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static int[] Clear(int[] array) {
        return Fill(array, 0);
    }

    public static int[] Copy(int[] sourceArray, int[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static int[] Copy(int[] sourceArray, int sourceIndex, int[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static int[] Resize(int[] array, int newSize) {
        return array == null ? new int[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static long[] Reverse(long[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static long[] Fill(long[] array, long value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static long[] Clear(long[] array) {
        return Fill(array, 0L);
    }

    public static long[] Copy(long[] sourceArray, long[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static long[] Copy(long[] sourceArray, int sourceIndex, long[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static long[] Resize(long[] array, int newSize) {
        return array == null ? new long[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static short[] Reverse(short[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static short[] Fill(short[] array, short value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static short[] Clear(short[] array) {
        return Fill(array, (short) 0);
    }

    public static short[] Copy(short[] sourceArray, short[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static short[] Copy(short[] sourceArray, int sourceIndex, short[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static short[] Resize(short[] array, int newSize) {
        return array == null ? new short[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static byte[] Reverse(byte[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static byte[] Fill(byte[] array, byte value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static byte[] Clear(byte[] array) {
        return Fill(array, (byte) 0);
    }

    public static byte[] Copy(byte[] sourceArray, byte[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static byte[] Copy(byte[] sourceArray, int sourceIndex, byte[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static byte[] Resize(byte[] array, int newSize) {
        return array == null ? new byte[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static char[] Reverse(char[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static char[] Fill(char[] array, char value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static char[] Clear(char[] array) {
        return Fill(array, '\0');
    }

    public static char[] Copy(char[] sourceArray, char[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static char[] Copy(char[] sourceArray, int sourceIndex, char[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static char[] Resize(char[] array, int newSize) {
        return array == null ? new char[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static float[] Reverse(float[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static float[] Fill(float[] array, float value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static float[] Clear(float[] array) {
        return Fill(array, 0f);
    }

    public static float[] Copy(float[] sourceArray, float[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static float[] Copy(float[] sourceArray, int sourceIndex, float[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static float[] Resize(float[] array, int newSize) {
        return array == null ? new float[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static double[] Reverse(double[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static double[] Fill(double[] array, double value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static double[] Clear(double[] array) {
        return Fill(array, 0d);
    }

    public static double[] Copy(double[] sourceArray, double[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static double[] Copy(double[] sourceArray, int sourceIndex, double[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static double[] Resize(double[] array, int newSize) {
        return array == null ? new double[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static boolean[] Reverse(boolean[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static boolean[] Fill(boolean[] array, boolean value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static boolean[] Clear(boolean[] array) {
        return Fill(array, false);
    }

    public static boolean[] Copy(boolean[] sourceArray, boolean[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static boolean[] Copy(boolean[] sourceArray, int sourceIndex, boolean[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    public static boolean[] Resize(boolean[] array, int newSize) {
        return array == null ? new boolean[newSize] : java.util.Arrays.copyOf(array, newSize);
    }
    public static <T> T[] Reverse(T[] array) {
        AsList(array).Reverse();
        return array;
    }

    public static <T> T[] Fill(T[] array, T value) {
        java.util.Arrays.fill(array, value);
        return array;
    }

    public static <T> T[] Clear(T[] array) {
        return Fill(array, null);
    }

    public static <T> T[] Copy(T[] sourceArray, T[] destinationArray, int length) {
        return Copy(sourceArray, 0, destinationArray, 0, length);
    }

    public static <T> T[] Copy(T[] sourceArray, int sourceIndex, T[] destinationArray, int destinationIndex, int length) {
        System.arraycopy(sourceArray, sourceIndex, destinationArray, destinationIndex, length);
        return destinationArray;
    }

    /** {@code array} made {@code newSize} long; a null one an array of objects, Java not knowing its type. */
    @SuppressWarnings("unchecked")
    public static <T> T[] Resize(T[] array, int newSize) {
        return array == null ? (T[]) new java.lang.Object[newSize] : java.util.Arrays.copyOf(array, newSize);
    }

    // Matched.
    public static boolean Exists(int[] array, Predicate<java.lang.Integer> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Integer Find(int[] array, Predicate<java.lang.Integer> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(int[] array, Predicate<java.lang.Integer> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(int[] array, Predicate<java.lang.Integer> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(int[] array, Predicate<java.lang.Integer> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(int[] array, Action1<java.lang.Integer> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(int[] array, Converter<java.lang.Integer, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(long[] array, Predicate<java.lang.Long> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Long Find(long[] array, Predicate<java.lang.Long> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(long[] array, Predicate<java.lang.Long> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(long[] array, Predicate<java.lang.Long> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(long[] array, Predicate<java.lang.Long> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(long[] array, Action1<java.lang.Long> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(long[] array, Converter<java.lang.Long, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(short[] array, Predicate<java.lang.Short> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Short Find(short[] array, Predicate<java.lang.Short> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(short[] array, Predicate<java.lang.Short> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(short[] array, Predicate<java.lang.Short> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(short[] array, Predicate<java.lang.Short> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(short[] array, Action1<java.lang.Short> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(short[] array, Converter<java.lang.Short, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(byte[] array, Predicate<java.lang.Byte> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Byte Find(byte[] array, Predicate<java.lang.Byte> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(byte[] array, Predicate<java.lang.Byte> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(byte[] array, Predicate<java.lang.Byte> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(byte[] array, Predicate<java.lang.Byte> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(byte[] array, Action1<java.lang.Byte> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(byte[] array, Converter<java.lang.Byte, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(char[] array, Predicate<java.lang.Character> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Character Find(char[] array, Predicate<java.lang.Character> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(char[] array, Predicate<java.lang.Character> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(char[] array, Predicate<java.lang.Character> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(char[] array, Predicate<java.lang.Character> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(char[] array, Action1<java.lang.Character> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(char[] array, Converter<java.lang.Character, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(float[] array, Predicate<java.lang.Float> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Float Find(float[] array, Predicate<java.lang.Float> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(float[] array, Predicate<java.lang.Float> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(float[] array, Predicate<java.lang.Float> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(float[] array, Predicate<java.lang.Float> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(float[] array, Action1<java.lang.Float> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(float[] array, Converter<java.lang.Float, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(double[] array, Predicate<java.lang.Double> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Double Find(double[] array, Predicate<java.lang.Double> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(double[] array, Predicate<java.lang.Double> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(double[] array, Predicate<java.lang.Double> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(double[] array, Predicate<java.lang.Double> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(double[] array, Action1<java.lang.Double> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(double[] array, Converter<java.lang.Double, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static boolean Exists(boolean[] array, Predicate<java.lang.Boolean> match) {
        return AsList(array).Exists(match);
    }

    public static java.lang.Boolean Find(boolean[] array, Predicate<java.lang.Boolean> match) {
        return AsList(array).Find(match);
    }

    public static java.lang.Object[] FindAll(boolean[] array, Predicate<java.lang.Boolean> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static int FindIndex(boolean[] array, Predicate<java.lang.Boolean> match) {
        return AsList(array).FindIndex(match);
    }

    public static boolean TrueForAll(boolean[] array, Predicate<java.lang.Boolean> match) {
        return AsList(array).TrueForAll(match);
    }

    public static void ForEach(boolean[] array, Action1<java.lang.Boolean> action) {
        AsList(array).ForEach(action);
    }

    public static <O> java.lang.Object[] ConvertAll(boolean[] array, Converter<java.lang.Boolean, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
    public static <T> boolean Exists(T[] array, Predicate<T> match) {
        return AsList(array).Exists(match);
    }

    public static <T> T Find(T[] array, Predicate<T> match) {
        return AsList(array).Find(match);
    }

    public static <T> java.lang.Object[] FindAll(T[] array, Predicate<T> match) {
        return AsList(array).FindAll(match).toArray();
    }

    public static <T> int FindIndex(T[] array, Predicate<T> match) {
        return AsList(array).FindIndex(match);
    }

    public static <T> boolean TrueForAll(T[] array, Predicate<T> match) {
        return AsList(array).TrueForAll(match);
    }

    public static <T> void ForEach(T[] array, Action1<T> action) {
        AsList(array).ForEach(action);
    }

    public static <I, O> java.lang.Object[] ConvertAll(I[] array, Converter<I, O> converter) {
        return AsList(array).ConvertAll(converter);
    }
}
