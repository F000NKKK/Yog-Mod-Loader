package dev.yog.actions;

import dev.yog.NativeBridge;
import dev.yog.YogNames;
import dev.yog.YogServiceHost;
import dev.yog.bus.YogTypes;
import dev.yog.data.YogItemTag;
import dev.yog.data.nbt.NbtTag;
import dev.yog.data.nbt.NbtValue;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.ItemStack;

import java.io.IOException;
import java.io.UncheckedIOException;

/**
 * A held stack's Yog data ({@code saved} items, docs/design/storage.md):
 * bytes by key in its typed {@code yog} compound, regardless of the game's
 * item storage representation.
 */
public final class YogItemData {
    private YogItemData() {}

    @YogServiceHost
    public static YogTypes.Record read(String player, boolean offHand, String key) {
        return of(held(player, offHand), key);
    }

    /** The bytes under {@code key} in {@code stack}'s Yog data (none: no stack, or none there). */
    public static YogTypes.Record of(ItemStack stack, String key) {
        try {
            var value = YogItemTag.field(stack, YogNames.Ns.YOG, key);
            return value != null && value.tag() == NbtTag.BYTE_ARRAY ? new YogTypes.Record(value.asBytes()) : null;
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    @YogServiceHost
    public static boolean write(String player, boolean offHand, String key, byte[] bytes) {
        return put(held(player, offHand), key, bytes);
    }

    /** Store a record in the same typed namespace used by server and client reads. */
    public static boolean put(ItemStack stack, String key, byte[] bytes) {
        try {
            return YogItemTag.putField(stack, YogNames.Ns.YOG, key, NbtValue.of(bytes));
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /** What {@code player} holds ({@code offHand}: in its other hand); none offline or empty. */
    private static ItemStack held(String player, boolean offHand) {
        ServerPlayer p = NativeBridge.playerByName(player);
        if (p == null) return null;
        ItemStack stack = p.getItemInHand(offHand ? InteractionHand.OFF_HAND : InteractionHand.MAIN_HAND);
        return stack.isEmpty() ? null : stack;
    }
}
