package dev.yog;
import net.minecraft.server.MinecraftServer;
public final class NativeBridge {
    public static volatile MinecraftServer server;
    public static MinecraftServer currentServer() { return server; }
}
