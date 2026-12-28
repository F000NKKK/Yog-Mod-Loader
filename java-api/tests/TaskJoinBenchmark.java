import dev.yog.script.threading.tasks.Task;
import java.lang.management.ManagementFactory;
import java.util.Arrays;

/** Local JDK microbenchmark; run against each verified API JAR separately. */
public final class TaskJoinBenchmark {
    private static volatile Task sink;
    private static final com.sun.management.ThreadMXBean BEAN =
            (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();

    public static void main(String[] args) {
        BEAN.setThreadAllocatedMemoryEnabled(true);
        long thread = Thread.currentThread().getId();
        for (int n : new int[]{2, 4, 16, 128}) {
            for (boolean repeated : new boolean[]{false, true}) {
                int count = Math.max(2_000, 200_000 / n);
                for (int trial = 0; trial < 4; trial++) {
                    run(n, repeated, count);
                }
                long[] bytes = new long[7];
                double[] nanos = new double[7];
                for (int trial = 0; trial < nanos.length; trial++) {
                    long allocated = BEAN.getThreadAllocatedBytes(thread);
                    long start = System.nanoTime();
                    run(n, repeated, count);
                    nanos[trial] = (System.nanoTime() - start) / (double) count;
                    bytes[trial] = (BEAN.getThreadAllocatedBytes(thread) - allocated) / count;
                }
                Arrays.sort(bytes);
                Arrays.sort(nanos);
                System.out.printf("%d %s %d %.1f%n", n, repeated ? "aliases" : "distinct",
                        bytes[3], nanos[3]);
            }
        }
    }

    private static void run(int n, boolean repeated, int count) {
        for (int i = 0; i < count; i++) {
            Task[] tasks = new Task[n];
            tasks[0] = new Task();
            tasks[1] = new Task();
            for (int j = 2; j < n; j++) {
                tasks[j] = repeated ? tasks[0] : new Task();
            }
            Task all = Task.WhenAll(tasks);
            if (all.IsCompleted()) {
                throw new AssertionError("early");
            }
            for (int j = n - 1; j >= 0; j--) {
                tasks[j].tryFinish();
            }
            if (!all.IsCompletedSuccessfully()) {
                throw new AssertionError("late");
            }
            sink = all;
        }
    }
}
