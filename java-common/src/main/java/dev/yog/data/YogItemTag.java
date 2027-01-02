package dev.yog.data;

import com.mojang.brigadier.exceptions.CommandSyntaxException;
import dev.yog.data.nbt.NbtValue;
import net.minecraft.world.item.ItemStack;

import java.io.IOException;

/** A stack's custom data, independent of the game's storage representation. */
public final class YogItemTag {
    private YogItemTag() {}

    /** Null denotes an empty stack, not a present stack with an empty compound. */
    public static NbtValue snapshot(ItemStack stack) throws IOException {
        return stack.isEmpty() ? null : YogNbtBridge.snapshot(ItemTagStorage.read(stack));
    }

    /** Replace custom data atomically, after the whole typed value has decoded. */
    public static boolean replace(ItemStack stack, NbtValue value) throws IOException {
        if (stack.isEmpty()) return false;
        ItemTagStorage.replace(stack, YogNbtBridge.materialize(value));
        return true;
    }

    /** Read a typed field in a namespaced compound without exposing the game's tag. */
    public static NbtValue field(ItemStack stack, String namespace, String key) throws IOException {
        if (stack == null || stack.isEmpty()) return null;
        return YogNbtBridge.field(ItemTagStorage.read(stack), namespace, key);
    }

    /** Replace one namespaced field; unrelated keys and components remain unchanged. */
    public static boolean putField(ItemStack stack, String namespace, String key, NbtValue value) throws IOException {
        if (stack == null || stack.isEmpty()) return false;
        var root = ItemTagStorage.detached(stack);
        YogNbtBridge.putField(root, namespace, key, value);
        ItemTagStorage.replace(stack, root);
        return true;
    }

    /** Text for callers whose explicit interchange format is SNBT. */
    public static String snbt(ItemStack stack) {
        return ItemTagStorage.read(stack).toString();
    }

    /** Parse explicit SNBT before replacing the custom data on a present stack. */
    public static boolean replaceSnbt(ItemStack stack, String snbt) throws CommandSyntaxException {
        if (stack.isEmpty()) return false;
        ItemTagStorage.replace(stack, MinecraftNbt.parse(snbt));
        return true;
    }

    /** Attach a nonempty supplied compound to a newly constructed stack. */
    public static void initializeSnbt(ItemStack stack, String snbt) throws CommandSyntaxException {
        var tag = MinecraftNbt.parse(snbt);
        if (!tag.isEmpty()) ItemTagStorage.replace(stack, tag);
    }
}
