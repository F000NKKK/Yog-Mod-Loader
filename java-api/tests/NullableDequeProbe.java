import dev.yog.script.collections.generic.List;
import dev.yog.script.collections.generic.Queue;
import dev.yog.script.collections.generic.Stack;
import java.util.Arrays;

/** Actual JVM collection storage must accept nullable generic elements. */
public final class NullableDequeProbe {
    public static void main(String[] args) {
        List<String> source = new List<>();
        source.Add("first");
        source.Add(null);
        source.Add("last");
        Queue<String> queue = new Queue<>(source);
        Stack<String> stack = new Stack<>(source);
        check(queue.Count() == 3 && stack.Count() == 3);
        check(queue.Contains(null) && stack.Contains(null));
        check(Arrays.equals(queue.ToArray(), new Object[]{"first", null, "last"}));
        check(Arrays.equals(stack.ToArray(), new Object[]{"last", null, "first"}));
        var cursor = queue.GetEnumerator();
        check(cursor.MoveNext() && "first".equals(cursor.Current()));
        check(cursor.MoveNext() && cursor.Current() == null);
        check(cursor.MoveNext() && "last".equals(cursor.Current()));
        check(!cursor.MoveNext());
        cursor.Reset();
        check(cursor.MoveNext() && "first".equals(cursor.Current()));
        check("first".equals(queue.Dequeue()));
        check("last".equals(stack.Pop()));
        check(queue.Peek() == null && stack.Peek() == null);
        check(queue.TryDequeue() == null && queue.Count() == 1);
        check(stack.TryPop() == null && stack.Count() == 1);
        check("last".equals(queue.Dequeue()));
        check("first".equals(stack.Pop()));
        check(queue.TryDequeue() == null && stack.TryPop() == null);
        empty(queue::Dequeue);
        empty(stack::Pop);
        empty(queue::Peek);
        empty(stack::Peek);

        for (int i = 0; i < 8192; i++) {
            String value = i % 3 == 0 ? null : Integer.toString(i);
            queue.Enqueue(value);
            stack.Push(value);
        }
        for (int i = 0; i < 8192; i++) {
            check(java.util.Objects.equals(queue.Dequeue(), i % 3 == 0 ? null : Integer.toString(i)));
            int j = 8191 - i;
            check(java.util.Objects.equals(stack.Pop(), j % 3 == 0 ? null : Integer.toString(j)));
        }
        queue.Enqueue(null);
        stack.Push(null);
        check(queue.Count() == 1 && stack.Count() == 1);
        queue.Clear();
        stack.Clear();
        check(!queue.Contains(null) && !stack.Contains(null));
        check(queue.Count() == 0 && stack.Count() == 0);
        identityAndIteration();
        randomized();
        System.out.println("PASS: nullable queue/stack storage, 16,384 ordered removals, 20,000 randomized steps");
    }

    private static void identityAndIteration() {
        Object marker = new Object();
        Queue<Object> queue = new Queue<>();
        queue.Enqueue(marker);
        queue.Enqueue(null);
        queue.Enqueue(marker);
        var iterator = queue.iterator();
        check(iterator.next() == marker);
        check(iterator.next() == null);
        iterator.remove();
        check(iterator.next() == marker && !iterator.hasNext());
        check(queue.Count() == 2 && !queue.Contains(null));
        check(queue.ToArray()[0] == marker && queue.ToArray()[1] == marker);
        Stack<Object> stack = new Stack<>();
        stack.Push(marker);
        stack.Push(null);
        check(stack.Pop() == null && stack.Pop() == marker);
    }

    private static void randomized() {
        var random = new java.util.Random(27);
        Queue<Integer> queue = new Queue<>();
        Stack<Integer> stack = new Stack<>();
        var fifo = new java.util.LinkedList<Integer>();
        var lifo = new java.util.LinkedList<Integer>();
        for (int i = 0; i < 20_000; i++) {
            Integer value = random.nextBoolean() ? null : random.nextInt(10);
            switch (random.nextInt(6)) {
                case 0, 1 -> {
                    queue.Enqueue(value);
                    fifo.addLast(value);
                    stack.Push(value);
                    lifo.addFirst(value);
                }
                case 2 -> {
                    check(java.util.Objects.equals(queue.TryDequeue(), fifo.pollFirst()));
                    check(java.util.Objects.equals(stack.TryPop(), lifo.pollFirst()));
                }
                case 3 -> {
                    check(java.util.Objects.equals(queue.TryPeek(), fifo.peekFirst()));
                    check(java.util.Objects.equals(stack.TryPeek(), lifo.peekFirst()));
                }
                case 4 -> {
                    check(queue.Contains(value) == fifo.contains(value));
                    check(stack.Contains(value) == lifo.contains(value));
                }
                case 5 -> {
                    check(Arrays.equals(queue.ToArray(), fifo.toArray()));
                    check(Arrays.equals(stack.ToArray(), lifo.toArray()));
                }
            }
            check(queue.Count() == fifo.size() && stack.Count() == lifo.size());
            if (i % 71 == 0) {
                queue.Clear();
                stack.Clear();
                fifo.clear();
                lifo.clear();
            }
        }
    }

    private static void empty(Runnable action) {
        try {
            action.run();
            throw new AssertionError("empty collection did not throw");
        } catch (IllegalStateException expected) {
            // Expected public empty-collection behavior.
        }
    }

    private static void check(boolean condition) {
        if (!condition) throw new AssertionError("nullable deque contract");
    }
}
