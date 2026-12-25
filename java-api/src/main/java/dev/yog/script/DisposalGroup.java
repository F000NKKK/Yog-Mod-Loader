package dev.yog.script;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.ArrayList;
import java.util.Objects;

/** Exclusive acquisition followed by a concurrently disposable group. */
public final class DisposalGroup implements IDisposable {
    private static final VarHandle RESOURCES;
    static {
        try {
            RESOURCES = MethodHandles.lookup().findVarHandle(
                DisposalGroup.class, "resources", ArrayList.class);
        } catch (ReflectiveOperationException error) {
            throw new ExceptionInInitializerError(error);
        }
    }

    // While acquiring is non-null, only that thread accesses the list
    // directly. Its volatile publication precedes the atomic detach.
    private ArrayList<IDisposable> resources = new ArrayList<>();
    private volatile Thread acquiring = Thread.currentThread();

    public void Add(IDisposable resource) {
        if (acquiring != Thread.currentThread()) {
            throw new IllegalStateException("resource acquisition is not owned by this thread");
        }
        resources.add(Objects.requireNonNull(resource));
    }

    /** Publish the fully acquired group. No more resources may be added. */
    public void CompleteAcquisition() {
        if (acquiring != Thread.currentThread()) {
            throw new IllegalStateException("resource acquisition is not owned by this thread");
        }
        acquiring = null;
    }

    @SuppressWarnings("unchecked")
    private ArrayList<IDisposable> detach() {
        var owner = acquiring;
        if (owner != null && owner != Thread.currentThread()) {
            throw new IllegalStateException("resource acquisition is still in progress");
        }
        var owned = (ArrayList<IDisposable>) RESOURCES.getAndSet(this, null);
        acquiring = null;
        return owned;
    }

    @Override
    public void Dispose() {
        var owned = detach();
        if (owned == null) {
            return;
        }
        RuntimeException failure = null;
        while (!owned.isEmpty()) {
            var resource = owned.remove(owned.size() - 1);
            try {
                resource.Dispose();
            } catch (RuntimeException | java.lang.Error error) {
                if (failure == null) {
                    failure = new RuntimeException("resource group disposal failed");
                }
                failure.addSuppressed(error);
            }
        }
        if (failure != null) {
            throw failure;
        }
    }
}
