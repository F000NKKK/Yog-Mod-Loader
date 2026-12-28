package dev.yog.script.threading.tasks;

import dev.yog.script.threading.ExecutionContext;

import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Objects;

/** Fail-fast join whose pending registrations live only until the join settles. */
final class TaskJoin {
    private final Task result = new Task();
    private final Map<Object, Object> context = ExecutionContext.capture();
    /** Remaining count and the intrusive pending list are guarded by this join. */
    private int remaining;
    private Registration pending;
    private boolean settled;
    // Two live witnesses prove the join still has independent alternatives.
    // Distinct joins and joins with two actual targets need no map; only
    // aliases across more than two groups require distinct-count tracking.
    private Registration firstWitness;
    private Registration secondWitness;
    private boolean groupedWitnesses;
    private IdentityHashMap<Task, Integer> repeatedTargets;

    private TaskJoin(int count) {
        remaining = count;
    }

    static Task start(Task[] tasks) {
        for (Task task : tasks) {
            Objects.requireNonNull(task);
        }
        if (tasks.length == 0) {
            Task empty = new Task();
            empty.finish();
            return empty;
        }
        TaskJoin join = new TaskJoin(tasks.length);
        ActivationDependency.forwardSolePending(join.result, tasks);
        for (Task task : tasks) {
            if (!join.observe(task)) {
                break;
            }
        }
        join.finishRegistration();
        return join.result;
    }

    /** Registration occurs before exposing the result. A concurrent input
     * completion cannot promote a dependency until the full join is known. */
    private synchronized void finishRegistration() {
        if (settled || result.activationWait != null || pending == null) {
            return;
        }
        Task dependency = selectWitnesses();
        if (dependency != null) {
            ActivationDependency.forwardNew(result, dependency);
        }
    }

    /** At most two entries are inspected in the ordinary distinct case.
     * If there are aliases, count them once rather than repeatedly scanning
     * an arbitrarily large repeated group as other inputs settle. */
    private Task selectWitnesses() {
        firstWitness = pending;
        secondWitness = null;
        groupedWitnesses = false;
        Task first = pending.task.observationTarget();
        boolean repeated = false;
        for (Registration entry = pending.next; entry != null; entry = entry.next) {
            if (entry.task.observationTarget() == first) {
                repeated = true;
            } else if (repeated) {
                selectGroupedWitness(first, entry);
                return null;
            } else {
                secondWitness = entry;
                return null;
            }
        }
        firstWitness = null;
        return first;
    }

    /** Two canonical groups need no counter: any successful observer of a
     * group proves that all its aliases have the same successful outcome. */
    private void selectGroupedWitness(Task first, Registration other) {
        Task second = other.task.observationTarget();
        for (Registration entry = other.next; entry != null; entry = entry.next) {
            Task target = entry.task.observationTarget();
            if (target != first && target != second) {
                countRepeatedTargets();
                return;
            }
        }
        secondWitness = other;
        groupedWitnesses = true;
    }

    private void countRepeatedTargets() {
        firstWitness = null;
        secondWitness = null;
        repeatedTargets = new IdentityHashMap<>();
        for (Registration entry = pending; entry != null; entry = entry.next) {
            repeatedTargets.merge(entry.task.observationTarget(), 1, Integer::sum);
        }
    }

    /** After successful companions retire, the genuinely necessary last
     * target becomes a graph edge. A cycle faults the join, rather than
     * escaping the companion's completion callback. No observers are invoked
     * while holding the join monitor or the activation graph gate. */
    private Throwable promoteDependency(Task completed, Registration registration) {
        if (registration == null || result.activationWait != null) {
            return null;
        }
        Task dependency;
        if (repeatedTargets != null) {
            dependency = retireRepeatedTarget(completed.observationTarget());
        } else if (groupedWitnesses) {
            dependency = retireWitnessGroup(completed.observationTarget());
        } else if (registration == firstWitness || registration == secondWitness) {
            dependency = selectWitnesses();
        } else {
            return null;
        }
        if (dependency == null) {
            return null;
        }
        try {
            ActivationDependency.link(result, dependency);
            return null;
        } catch (IllegalStateException cycle) {
            return cycle;
        }
    }

    private Task retireWitnessGroup(Task target) {
        Task first = firstWitness.task.observationTarget();
        Task second = secondWitness.task.observationTarget();
        assert target == first || target == second;
        firstWitness = null;
        secondWitness = null;
        groupedWitnesses = false;
        return target == first ? second : first;
    }

    private Task retireRepeatedTarget(Task target) {
        int count = repeatedTargets.get(target);
        if (count == 1) {
            repeatedTargets.remove(target);
        } else {
            repeatedTargets.put(target, count - 1);
        }
        if (repeatedTargets.size() != 1) {
            return null;
        }
        Task dependency = repeatedTargets.keySet().iterator().next();
        repeatedTargets = null;
        return dependency;
    }

    private boolean observe(Task task) {
        synchronized (this) {
            if (settled) {
                return false;
            }
            if (!task.IsCompleted()) {
                Registration registration = new Registration(this, task);
                if (task.tryAddObserver(registration)) {
                    registration.next = pending;
                    if (pending != null) {
                        pending.previous = registration;
                    }
                    pending = registration;
                    return true;
                }
            }
        }
        completed(task, null);
        return task.IsCompletedSuccessfully();
    }

    private void completedInContext(Registration registration) {
        if (context.isEmpty()) {
            completed(registration.task, registration);
            return;
        }
        Map<Object, Object> previous = ExecutionContext.capture();
        ExecutionContext.restore(context);
        try {
            completed(registration.task, registration);
        } finally {
            ExecutionContext.restore(previous);
        }
    }

    private void completed(Task task, Registration registration) {
        Registration retired;
        Throwable failure;
        synchronized (this) {
            if (settled) {
                return;
            }
            if (registration != null) {
                unlink(registration);
            }
            failure = task.failureOf();
            if (failure == null && --remaining != 0) {
                failure = promoteDependency(task, registration);
                if (failure == null) {
                    return;
                }
            }
            settled = true;
            repeatedTargets = null;
            firstWitness = null;
            secondWitness = null;
            groupedWitnesses = false;
            retired = pending;
            pending = null;
        }
        // A task can already have detached its callbacks. Retire our nodes
        // before publication, without holding the join or a task's monitor.
        while (retired != null) {
            Registration next = retired.next;
            retired.retire();
            retired = next;
        }
        if (failure == null) {
            result.finish();
        } else {
            result.fail(failure);
        }
    }

    /** Called under the join monitor; finished tasks must not be retained. */
    private void unlink(Registration registration) {
        if (registration.previous == null) {
            pending = registration.next;
        } else {
            registration.previous.next = registration.next;
        }
        if (registration.next != null) {
            registration.next.previous = registration.previous;
        }
        registration.previous = null;
        registration.next = null;
        registration.join = null;
    }

    private static final class Registration implements Runnable {
        private final Task task;
        private volatile TaskJoin join;
        private Registration previous;
        private Registration next;

        Registration(TaskJoin join, Task task) {
            this.join = join;
            this.task = task;
        }

        @Override
        public void run() {
            TaskJoin active = join;
            if (active != null) {
                active.completedInContext(this);
            }
        }

        void retire() {
            join = null;
            previous = null;
            next = null;
            task.removeObserver(this);
        }
    }
}
