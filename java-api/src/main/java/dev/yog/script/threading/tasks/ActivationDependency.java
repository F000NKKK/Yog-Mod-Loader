package dev.yog.script.threading.tasks;

/**
 * Wait edges for cached async activation. A task owns its single actual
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
    static void forwardNew(Task result, Task predecessor) {
        Task target = identity(predecessor);
        if (!target.activationSettled()) {
            result.activationWait = target;
        }
    }

    /** Register a real wait, not a mere reference to an unresolved task. */
    public static void link(Task waiter, Task awaited) {
        Task target = identity(awaited);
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
                    throw new IllegalStateException("recursive AsyncOnce initialization");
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

    private static Task identity(Task target) {
        Task next;
        while ((next = target.activationTarget()) != target) {
            target = next;
        }
        return target;
    }
}
