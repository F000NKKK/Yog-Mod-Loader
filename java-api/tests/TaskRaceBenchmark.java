import dev.yog.script.threading.tasks.Task;
import java.lang.management.ManagementFactory;
import java.util.Arrays;
import java.util.List;

/** Local JDK microbenchmark; run against each verified API JAR separately. */
public final class TaskRaceBenchmark {
    private static volatile Task sink;
    private static final int CALLS = 100_000;

    public static void main(String[] args) throws Exception {
        var bean = (com.sun.management.ThreadMXBean) ManagementFactory.getThreadMXBean();
        bean.setThreadAllocatedMemoryEnabled(true);
        long thread = Thread.currentThread().threadId();
        var waiting = Task.class.getDeclaredField("waiting");
        waiting.setAccessible(true);

        for (boolean ready : new boolean[]{true, false}) {
            for (int warm = 0; warm < 3; warm++) {
                var loser = new Task();
                run(loser, ready);
                loser.finish();
            }
            long[] bytes = new long[7];
            double[] nanos = new double[7];
            int retained = -1;
            for (int trial = 0; trial < nanos.length; trial++) {
                var loser = new Task();
                long allocated = bean.getThreadAllocatedBytes(thread);
                long start = System.nanoTime();
                run(loser, ready);
                nanos[trial] = (System.nanoTime() - start) / (double) CALLS;
                bytes[trial] = (bean.getThreadAllocatedBytes(thread) - allocated) / CALLS;
                retained = ((List<?>) waiting.get(loser)).size();
                loser.finish();
            }
            Arrays.sort(bytes);
            Arrays.sort(nanos);
            System.out.printf("%s winner: retained=%d allocated=%d bytes/race median=%.2f ns/race%n",
                    ready ? "ready" : "pending", retained, bytes[3], nanos[3]);
        }
    }

    private static void run(Task loser, boolean ready) {
        for (int i = 0; i < CALLS; i++) {
            Task winner = ready ? Task.CompletedTask() : new Task();
            var race = Task.WhenAny(new Task[]{loser, winner});
            if (!ready) {
                winner.finish();
            }
            sink = race.Result();
        }
    }
}
