package net.minecraft.server;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ConcurrentLinkedQueue;
import net.minecraft.server.level.ServerPlayer;

public final class MinecraftServer {
    private final Thread owner = Thread.currentThread();
    private final ConcurrentLinkedQueue<Runnable> queue = new ConcurrentLinkedQueue<>();
    public final List<ServerPlayer> players = new ArrayList<>();
    public int enumerations;
    public boolean isSameThread() { return Thread.currentThread() == owner; }
    public void execute(Runnable task) { queue.add(task); }
    public int pending() { return queue.size(); }
    public PlayerList getPlayerList() {
        if (!isSameThread()) throw new AssertionError("game list touched from foreign thread");
        enumerations++;
        return new PlayerList(players);
    }
    public void drain() {
        if (!isSameThread()) throw new AssertionError("wrong thread");
        Runnable task;
        while ((task = queue.poll()) != null) task.run();
    }
    public record PlayerList(List<ServerPlayer> getPlayers) {}
}
