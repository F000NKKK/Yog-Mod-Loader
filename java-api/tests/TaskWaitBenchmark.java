import dev.yog.script.TimeSpan;
import dev.yog.script.threading.tasks.Task;
import java.lang.management.ManagementFactory;
import java.util.Arrays;
import java.util.List;

/** Local JDK microbenchmark; run against each verified API JAR separately. */
public final class TaskWaitBenchmark {
    private static volatile int sink;
    private static final int CALLS = 100_000;

    public static void main(String[] args) throws Exception {
        var bean = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
        bean.setThreadAllocatedMemoryEnabled(true);
        long thread = Thread.currentThread().threadId();
        var waiting = Task.class.getDeclaredField("waiting");
        waiting.setAccessible(true);

        for (int warm = 0; warm < 3; warm++) {
            var task = new Task();
            poll(task);
            task.finish();
        }

        long[] bytes = new long[7];
        double[] nanos = new double[7];
        int retained = -1;
        for (int run = 0; run < nanos.length; run++) {
            var task = new Task();
            long allocated = bean.getThreadAllocatedBytes(thread);
            long start = System.nanoTime();
            poll(task);
            nanos[run] = (System.nanoTime() - start) / (double) CALLS;
            bytes[run] = (bean.getThreadAllocatedBytes(thread) - allocated) / CALLS;
            retained = ((List<?>) waiting.get(task)).size();
            task.finish();
        }
        Arrays.sort(bytes);
        Arrays.sort(nanos);
        System.out.printf("retained=%d allocated=%d bytes/poll median=%.2f ns/poll%n",
                retained, bytes[3], nanos[3]);
    }

    private static void poll(Task task) {
        for (int i = 0; i < CALLS; i++) {
            if (task.Wait(TimeSpan.Zero)) {
                sink++;
            }
        }
    }
}
