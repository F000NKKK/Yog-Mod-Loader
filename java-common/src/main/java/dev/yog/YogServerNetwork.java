package dev.yog;

import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerPlayer;

/** Server-owned network dispatch shared by all Minecraft versions and loaders. */
public final class YogServerNetwork {
    private YogServerNetwork() {}

    // Network admission ends at Stopping, but the general world bridge must
    // remain usable for the final Saving event and its persistence callbacks.
    private static volatile MinecraftServer accepting;

    public static void serverStarted(MinecraftServer server) { accepting = server; }
    public static void serverStopping() { accepting = null; }

    /**
     * Accept a packet for all players online at dispatch time. The bus decoder
     * has already materialized the payload independently of the caller's arena.
     * Only the server thread may enumerate the live player list. An old queued
     * packet cannot cross a server restart. True means accepted, not delivered.
     */
    @YogServiceHost
    public static boolean broadcastToPlayers(String channel, byte[] data) {
        MinecraftServer server = accepting;
        if (server == null || NativeBridge.currentServer() != server || channel.isEmpty()
                || (channel.length() > 65535 / 3
                    && channel.getBytes(java.nio.charset.StandardCharsets.UTF_8).length > 65535)) return false;
        if (server.isSameThread()) {
            broadcast(server, channel, data);
        } else {
            server.execute(() -> {
                if (accepting == server && NativeBridge.currentServer() == server) broadcast(server, channel, data);
            });
        }
        return true;
    }

    private static void broadcast(MinecraftServer server, String channel, byte[] data) {
        for (ServerPlayer player : server.getPlayerList().getPlayers()) {
            YogPlatform.sendToClient(player, channel, data);
        }
    }
}
