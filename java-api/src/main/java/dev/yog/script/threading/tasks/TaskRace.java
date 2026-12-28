package dev.yog.script.threading.tasks;

import dev.yog.script.threading.ExecutionContext;

import java.util.Map;
import java.util.Objects;

/** One winner; outstanding runtime observers retire before its result is published. */
final class TaskRace<T extends Task> {
    private final Task1<T> result = new Task1<>();
    private final Map<Object, Object> context = ExecutionContext.capture();
    /** Both guarded by this race; registration nodes also form its retirement list. */
    private Registration<T> pending;
    private boolean won;

    static <T extends Task> Task1<T> start(T[] tasks) {
        // Reject malformed input before installing observers on valid tasks.
        // An already completed input needs no observer or race allocation.
        T completed = null;
        for (T task : tasks) {
            Objects.requireNonNull(task);
            if (completed == null && task.IsCompleted()) {
                completed = task;
            }
        }
        if (completed != null) {
            return Task.FromResult(completed);
        }
        if (tasks.length == 0) {
            return new Task1<>();
        }
        TaskRace<T> race = new TaskRace<>();
        if (tasks.length == 1) {
            T only = tasks[0];
            ActivationDependency.forwardNew(race.result, only);
            race.observe(only);
            return race.result;
        }
        for (T task : tasks) {
            if (!race.observe(task)) {
                break;
            }
        }
        return race.result;
    }

    private boolean observe(T task) {
        synchronized (this) {
            if (won) {
                return false;
            }
            if (!task.IsCompleted()) {
                Registration<T> registration = new Registration<>(this, task);
                if (task.tryAddObserver(registration)) {
                    // A concurrent completion may already have taken the
                    // task's list, but its callback cannot claim this race
                    // until this registration is recorded.
                    registration.next = pending;
                    pending = registration;
                    return true;
                }
            }
        }
        win(task);
        return false;
    }

    private void winInContext(T winner) {
        if (context.isEmpty()) {
            win(winner);
            return;
        }
        Map<Object, Object> previous = ExecutionContext.capture();
        ExecutionContext.restore(context);
        try {
            win(winner);
        } finally {
            ExecutionContext.restore(previous);
        }
    }

    private void win(T winner) {
        Registration<T> retired;
        synchronized (this) {
            if (won) {
                return;
            }
            won = true;
            retired = pending;
            pending = null;
        }
        // No race or task monitor held while detaching or publishing the
        // result; observers can reenter this or another race safely.
        while (retired != null) {
            Registration<T> next = retired.next;
            retired.next = null;
            retired.retire();
            retired = next;
        }
        result.finish(winner);
    }

    private static final class Registration<T extends Task> implements Runnable {
        private final T task;
        // A task may already have detached its completion batch. Clearing
        // this reference releases the race and captured context then too.
        private volatile TaskRace<T> race;
        private Registration<T> next;

        Registration(TaskRace<T> race, T task) {
            this.task = task;
            this.race = race;
        }

        @Override
        public void run() {
            TaskRace<T> active = race;
            if (active != null) {
                active.winInContext(task);
            }
        }

        void retire() {
            race = null;
            task.removeObserver(this);
        }
    }
}
