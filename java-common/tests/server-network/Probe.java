package dev.yog;
import java.util.concurrent.atomic.AtomicBoolean;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;
public final class Probe {
    static void require(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }
    static void worker(String channel, byte[] data) throws InterruptedException {
        var accepted = new AtomicBoolean();
        var thread = new Thread(() -> accepted.set(YogServerNetwork.broadcastToPlayers(channel, data)));
        thread.start();
        thread.join(2000);
        require(!thread.isAlive() && accepted.get(), "worker must not block for the game thread");
    }
    public static void main(String[] args) throws Exception {
        byte[] data = {0, 127, (byte)128, (byte)255};
        String channel = "test:display";
        require(!YogServerNetwork.broadcastToPlayers(channel, data), "no server");
        for (int count : new int[]{0, 1, 100}) {
            var server = new MinecraftServer();
            NativeBridge.server = server;
            YogServerNetwork.serverStarted(server);
            for (int i = 0; i < count; i++) server.players.add(new ServerPlayer(i));
            YogPlatform.packets.clear();
            require(YogServerNetwork.broadcastToPlayers(channel, data), "same thread");
            require(server.enumerations == 1 && YogPlatform.packets.size() == count, "one enumeration");
            require(YogPlatform.packets.stream().allMatch(p -> p.payload() == data && p.channel().equals(channel)), "one shared payload");
            YogPlatform.packets.clear();
            worker(channel, data);
            require(server.pending() == 1 && server.enumerations == 1 && YogPlatform.packets.isEmpty(), "queued one job without reading players");
            server.players.add(new ServerPlayer(count));
            server.drain();
            require(server.enumerations == 2 && YogPlatform.packets.size() == count+1, "live audience at dispatch");
            for (int i=0;i<YogPlatform.packets.size();i++) {
                var sent = YogPlatform.packets.get(i);
                require(sent.player().id() == i && sent.payload() == data && sent.channel().equals(channel), "exact fanout");
            }
            YogPlatform.packets.clear();
            worker(channel, data);
            YogServerNetwork.serverStopping();
            require(NativeBridge.currentServer() == server, "final saving retains general world bridge");
            require(!YogServerNetwork.broadcastToPlayers(channel, data), "network stopped before final save");
            server.drain();
            require(YogPlatform.packets.isEmpty(), "stopped server rejects queued packet");
            YogServerNetwork.serverStarted(server);
            worker(channel, data);
            YogServerNetwork.serverStopping();
            NativeBridge.server = new MinecraftServer();
            YogServerNetwork.serverStarted(NativeBridge.server);
            server.drain();
            require(YogPlatform.packets.isEmpty(), "old server's queued packet cannot reach new server");
        }
        require(!YogServerNetwork.broadcastToPlayers("",data), "empty channel");
        require(!YogServerNetwork.broadcastToPlayers("x".repeat(65536),data), "overflow channel");
        System.out.println("PASS server dispatch: 0/1/100 players, single enumeration, live audience, non-blocking worker, server restart, byte preservation");
    }
}
