package dev.yog.data;

import com.mojang.brigadier.exceptions.CommandSyntaxException;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.TagParser;

/** Adapts the version's NBT read budget and text parser. */
final class MinecraftNbt {
    private MinecraftNbt() {}

    static NbtAccounter budget(long bytes) {
        return NbtAccounter.create(bytes);
    }

    static CompoundTag parse(String snbt) throws CommandSyntaxException {
        return TagParser.parseCompoundFully(snbt);
    }
}
