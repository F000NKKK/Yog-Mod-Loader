package dev.yog;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.server.level.ServerPlayer;
public final class YogPlatform {
    public record Sent(ServerPlayer player, String channel, byte[] payload) {}
    public static final List<Sent> packets = new ArrayList<>();
    public static void sendToClient(ServerPlayer player, String channel, byte[] payload) {
        if (!NativeBridge.currentServer().isSameThread()) throw new AssertionError("send off server thread");
        packets.add(new Sent(player, channel, payload));
    }
}
