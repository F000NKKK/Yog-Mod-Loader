package dev.yog;

import dev.yog.data.YogItemTag;
import dev.yog.data.nbt.NbtBinary;
import dev.yog.data.nbt.NbtValue;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.Map;

/** Opt-in test of actual vanilla ItemStack storage on each Minecraft version. */
public final class ItemTagProbe {
    private static void check(boolean value, String message) {
        if (!value) throw new AssertionError(message);
    }

    private static void invalidRoot(ItemStack stack, NbtValue before) throws Exception {
        try {
            YogItemTag.replace(stack, NbtValue.of(1));
            throw new AssertionError("Non-compound accepted");
        } catch (IOException expected) {
            check(before.equals(YogItemTag.snapshot(stack)), "Invalid replacement changed stack");
        }
    }

    private static void text(ItemStack stack, NbtValue before) throws Exception {
        try {
            YogItemTag.replaceSnbt(stack, "{");
            throw new AssertionError("Invalid SNBT accepted");
        } catch (com.mojang.brigadier.exceptions.CommandSyntaxException expected) {
            check(before.equals(YogItemTag.snapshot(stack)), "Invalid SNBT changed stack");
        }
        check(YogItemTag.replaceSnbt(stack, "{x:42}"), "Explicit SNBT write");
        check(YogItemTag.snapshot(stack).asCompound().get("x").asInt() == 42, "SNBT/typed parity");
        check(YogItemTag.snbt(stack).contains("42"), "Explicit SNBT read");
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        run(args);
    }

    static void run(String[] args) throws Exception {
        boolean components = Boolean.parseBoolean(args[1]);
        // Before data components, damage lives in the same tag, not a separate field.
        var item = components ? Items.DIAMOND_PICKAXE : Items.DIAMOND;
        var stack = new ItemStack(item);
        if (components) stack.setDamageValue(7);
        var limits = NbtBinary.Limits.defaults();
        check(YogItemTag.snapshot(ItemStack.EMPTY) == null, "Empty stack snapshot");
        check(!YogItemTag.replace(ItemStack.EMPTY, NbtValue.compound(Map.of())), "Empty stack modified");
        check(YogItemTag.snapshot(stack).asCompound().isEmpty(), "New stack custom data");
        check(!YogItemTag.replaceSnbt(ItemStack.EMPTY, "{x:42}"), "Empty stack text write");
        YogItemTag.initializeSnbt(stack, "{x:42}");
        var initialized = YogItemTag.snapshot(stack);
        check(initialized.asCompound().get("x").asInt() == 42, "Stack initialization");
        YogItemTag.initializeSnbt(stack, "{}");
        check(initialized.equals(YogItemTag.snapshot(stack)), "Empty initialization erased data");
        int matched = 0;
        for (String line : Files.readAllLines(Path.of(args[0]))) {
            var cells = line.split("\t", 2);
            if (cells[1].equals("ERROR")) continue;
            byte[] expected = HexFormat.of().parseHex(cells[1]);
            var value = NbtBinary.readNetwork(expected, limits);
            check(YogItemTag.replace(stack, value), "Replace refused");
            check(Arrays.equals(expected, NbtBinary.writeNetwork(YogItemTag.snapshot(stack))), cells[0]);
            check(stack.getItem() == item && stack.getCount() == 1, "Item identity or count changed");
            if (components) check(stack.getDamageValue() == 7, "Other component changed");
            matched++;
        }
        check(matched == 96, "Incomplete fixture corpus");
        var before = NbtValue.compound(Map.of("yog", NbtValue.compound(Map.of("saved", NbtValue.of(new byte[] {1, 2})))));
        check(YogItemTag.replace(stack, before), "Saved record replacement");
        var detached = YogItemTag.snapshot(stack);
        invalidRoot(stack, before);
        text(stack, before);
        check(detached.equals(before), "Snapshot tracks a later mutation");
        check(YogItemTag.replace(stack, NbtValue.compound(Map.of())), "Empty compound replacement");
        check(YogItemTag.snapshot(stack).asCompound().isEmpty(), "Old custom fields survived replacement");
        if (components) check(stack.getDamageValue() == 7, "Other component changed on clear");
        System.out.println("ItemTag: " + matched + " exact round trips and mutation checks");
    }
}
