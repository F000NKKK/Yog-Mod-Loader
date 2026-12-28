package dev.yog.script.threading.tasks;

import dev.yog.script.threading.ExecutionContext;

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
        if (tasks.length == 1) {
            Task only = tasks[0];
            ActivationDependency.forwardNew(join.result, only);
            join.observe(only);
            return join.result;
        }
        for (Task task : tasks) {
            if (!join.observe(task)) {
                break;
            }
        }
        return join.result;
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
                return;
            }
            settled = true;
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
