package dev.yog.actions;

import dev.yog.NativeBridge;
import dev.yog.YogNames;
import dev.yog.YogServiceHost;
import dev.yog.bus.YogTypes;
import dev.yog.data.YogItemTag;
import dev.yog.data.DataKind;
import dev.yog.data.DataValue;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.ItemStack;

import java.io.IOException;
import java.io.UncheckedIOException;

/**
 * A held stack's typed custom data and namespaced saved records, regardless
 * of the game's item storage representation.
 */
public final class YogItemData {
    private YogItemData() {}

    @YogServiceHost
    public static DataValue readMain(String player) {
        return snapshot(held(player, InteractionHand.MAIN_HAND));
    }

    @YogServiceHost
    public static DataValue readOff(String player) {
        return snapshot(held(player, InteractionHand.OFF_HAND));
    }

    @YogServiceHost
    public static boolean writeMain(String player, DataValue value) {
        return replace(held(player, InteractionHand.MAIN_HAND), value);
    }

    @YogServiceHost
    public static boolean writeOff(String player, DataValue value) {
        return replace(held(player, InteractionHand.OFF_HAND), value);
    }

    private static DataValue snapshot(ItemStack stack) {
        if (stack == null) return null;
        try {
            return YogItemTag.snapshot(stack);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    private static boolean replace(ItemStack stack, DataValue value) {
        if (stack == null || value == null || value.kind() != DataKind.COMPOUND) return false;
        try {
            return YogItemTag.replace(stack, value);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    @YogServiceHost
    public static YogTypes.Record read(String player, boolean offHand, String key) {
        return of(held(player, offHand ? InteractionHand.OFF_HAND : InteractionHand.MAIN_HAND), key);
    }

    /** The bytes under {@code key} in {@code stack}'s Yog data (none: no stack, or none there). */
    public static YogTypes.Record of(ItemStack stack, String key) {
        try {
            var value = YogItemTag.field(stack, YogNames.Ns.YOG, key);
            return value != null && value.kind() == DataKind.BYTE_ARRAY ? new YogTypes.Record(value.asBytes()) : null;
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    @YogServiceHost
    public static boolean write(String player, boolean offHand, String key, byte[] bytes) {
        return put(held(player, offHand ? InteractionHand.OFF_HAND : InteractionHand.MAIN_HAND), key, bytes);
    }

    /** Store a record in the same typed namespace used by server and client reads. */
    public static boolean put(ItemStack stack, String key, byte[] bytes) {
        try {
            return YogItemTag.putField(stack, YogNames.Ns.YOG, key, DataValue.of(bytes));
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /** What {@code player} holds in the named hand; none offline or empty. */
    private static ItemStack held(String player, InteractionHand hand) {
        ServerPlayer p = NativeBridge.playerByName(player);
        if (p == null) return null;
        ItemStack stack = p.getItemInHand(hand);
        return stack.isEmpty() ? null : stack;
    }
}
