package dev.yog;
import dev.yog.bus.YogServices;
import dev.yog.bus.YogHostedServices;
import dev.yog.data.DataValue;
import dev.yog.data.YogFrame;
import java.util.Map;
public final class TypedServiceProbe {
    private static void verify(YogBus.Handler handler, byte[] request) {
        var out = new YogBus.Out(null, 0);
        if (handler.handle(YogMessage.of(YogBus.OK, request), out) != YogBus.OK) throw new AssertionError("host method failed");
        var reply = new YogFrame.Unpacker(out.taken());
        if (reply.getBool()) throw new AssertionError("offline response should be absent/false");
        reply.finish();
    }
    public static void main(String[] args) {
        var value = DataValue.compound(Map.of("x", DataValue.of(42)));
        verify(YogHostedServices::playerHeldItemCustomData, new YogServices.Player.HeldItemCustomData("offline").toFrame());
        verify(YogHostedServices::playerOffhandItemCustomData, new YogServices.Player.OffhandItemCustomData("offline").toFrame());
        verify(YogHostedServices::playerSetHeldItemCustomData, new YogServices.Player.SetHeldItemCustomData("offline", value).toFrame());
        verify(YogHostedServices::playerSetOffhandItemCustomData, new YogServices.Player.SetOffhandItemCustomData("offline", value).toFrame());
        System.out.println("PASS: four actual generated host dispatches with offline player lookup");
    }
}
