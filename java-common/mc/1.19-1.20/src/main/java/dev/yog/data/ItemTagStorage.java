package dev.yog.data;

import net.minecraft.nbt.CompoundTag;
import net.minecraft.world.item.ItemStack;

/** Item custom data lives in the stack's legacy tag. */
final class ItemTagStorage {
    private ItemTagStorage() {}

    static CompoundTag read(ItemStack stack) {
        CompoundTag tag = stack.getTag();
        return tag == null ? new CompoundTag() : tag;
    }

    static CompoundTag detached(ItemStack stack) {
        return read(stack).copy();
    }

    static void replace(ItemStack stack, CompoundTag tag) {
        stack.setTag(tag);
    }
}
