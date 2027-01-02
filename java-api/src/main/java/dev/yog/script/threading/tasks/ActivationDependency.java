package dev.yog.script.threading.tasks;

/**
 * Wait edges for cached async activation and lifetime disposal. A task owns its single actual
 * awaited/forwarded dependency; no global map retains abandoned activations.
 * The short gate serializes edge insertion so concurrent closing edges cannot
 * both miss a cycle. It never invokes a factory, continuation or task monitor.
 */
public final class ActivationDependency {
    private ActivationDependency() {}

    private static final Object GATE = new Object();

    /**
     * A freshly allocated, not-yet-exposed forwarding result has exactly
     * one predecessor. No path can already reference this result, so no
     * graph traversal or gate is needed before installing its observer.
     */
    public static void forwardNew(Task result, Task predecessor) {
        Task target = predecessor.observationTarget();
        if (!target.activationSettled()) {
            result.activationWait = target;
            result.inheritWaitGuard(target);
        }
    }

    /** A combination with successful companions or repeated aliases of one
     * unresolved observation target still has only one actual dependency.
     * Two independent unresolved targets may settle a fail-fast join or a
     * race without each other, so neither is a necessary predecessor. */
    static void forwardSolePending(Task result, Task[] tasks) {
        Task dependency = null;
        for (Task task : tasks) {
            Task target = task.observationTarget();
            if (target.IsCompletedSuccessfully()) {
                continue;
            }
            if (target.activationSettled() || (dependency != null && dependency != target)) {
                return;
            }
            dependency = target;
        }
        if (dependency != null) {
            forwardNew(result, dependency);
        }
    }

    /** Register a real wait, not a mere reference to an unresolved task. */
    public static void link(Task waiter, Task awaited) {
        Task target = awaited.observationTarget();
        if (waiter.activationSettled() || target.activationSettled()) {
            return;
        }
        synchronized (GATE) {
            if (waiter.activationSettled() || target.activationSettled()) {
                return;
            }
            for (Task next = target; next != null && !next.activationSettled();
                    next = next.activationWait) {
                if (next == waiter) {
                    if (waiter.activationSettled()) {
                        return;
                    }
                    throw new IllegalStateException("cyclic task dependency: recursive AsyncOnce initialization or asynchronous disposal");
                }
            }
            waiter.activationWait = target;
            // Settlement does not hold this gate while publishing the task.
            // If it raced the insertion, do not leave a completed edge behind.
            if (waiter.activationSettled()) {
                waiter.activationWait = null;
            }
        }
    }

    /** Retire the wait when the machine resumes or the task settles. */
    static void clear(Task waiter) {
        if (waiter.activationWait == null) {
            return;
        }
        synchronized (GATE) {
            waiter.activationWait = null;
        }
    }
}
