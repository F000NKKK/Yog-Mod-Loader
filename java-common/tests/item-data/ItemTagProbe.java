package dev.yog;

import dev.yog.data.DataLimits;
import dev.yog.data.DataDocument;
import dev.yog.actions.YogItemData;
import dev.yog.data.YogItemTag;
import dev.yog.data.NbtBinary;
import dev.yog.data.DataValue;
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

    private static void invalidRoot(ItemStack stack, DataValue before) throws Exception {
        try {
            YogItemTag.replace(stack, DataValue.of(1));
            throw new AssertionError("Non-compound accepted");
        } catch (IOException expected) {
            check(before.equals(YogItemTag.snapshot(stack)), "Invalid replacement changed stack");
        }
    }

    private static void text(ItemStack stack, DataValue before) throws Exception {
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

    private static void savedRecords(ItemStack stack) throws Exception {
        var before = DataValue.compound(Map.of(
                "other", DataValue.of((short) 42),
                "yog", DataValue.compound(Map.of("old", DataValue.of(new byte[] {1, 2}), "keep", DataValue.of(99)))));
        check(YogItemTag.replace(stack, before), "Initial record");
        check(Arrays.equals(YogItemData.of(stack, "old").bytes(), new byte[] {1, 2}), "Legacy record read through host action");
        byte[] source = {3, 4};
        check(YogItemData.put(stack, "new", source), "New record through host action");
        source[0] = 9;
        var actual = YogItemTag.snapshot(stack);
        check(actual.field("other").asShort() == 42, "Unrelated root field lost");
        check(actual.field("yog").field("keep").asInt() == 99, "Unrelated namespace field lost");
        check(Arrays.equals(actual.field("yog").field("old").asBytes(), new byte[] {1, 2}), "Old record lost");
        check(Arrays.equals(actual.field("yog").field("new").asBytes(), new byte[] {3, 4}), "Record aliases caller");
        check(Arrays.equals(YogItemData.of(stack, "new").bytes(), new byte[] {3, 4}), "Host action read after write");
        check(YogItemData.of(stack, "missing") == null, "Missing record");
        check(YogItemData.of(stack, "keep") == null, "Wrong record type");
        check(YogItemData.of(null, "old") == null, "Missing stack");
        check(!YogItemData.put(null, "new", source), "Missing stack written");
        check(YogItemData.of(ItemStack.EMPTY, "old") == null, "Empty stack record");
        check(!YogItemData.put(ItemStack.EMPTY, "new", source), "Empty stack record written");
        check(YogItemTag.field(stack, "yog", "missing") == null, "Missing key");
        check(YogItemTag.field(stack, "other", "missing") == null, "Noncompound namespace");
        check(YogItemTag.field(ItemStack.EMPTY, "yog", "old") == null, "Empty stack key");
        check(!YogItemTag.putField(ItemStack.EMPTY, "yog", "new", DataValue.of(7)), "Empty stack written");
        check(YogItemTag.putField(stack, "other", "new", DataValue.of(7)), "Replace malformed namespace");
        check(YogItemTag.field(stack, "other", "new").asInt() == 7, "Namespace recovery");
        check(actual.field("other").asShort() == 42, "Detached snapshot mutated");
        check(YogItemTag.snapshot(stack).field("yog").equals(actual.field("yog")), "Other namespace changed");
        // A non-serializable replacement must not leave the original data half-edited.
        var unchanged = YogItemTag.snapshot(stack);
        try {
            YogItemTag.putField(stack, "yog", "new", DataValue.of("\ud800"));
            throw new AssertionError("Invalid Unicode accepted");
        } catch (IOException expected) {
            check(unchanged.equals(YogItemTag.snapshot(stack)), "Failed field write mutated stack");
        }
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
        var limits = DataLimits.defaults();
        check(YogItemTag.snapshot(ItemStack.EMPTY) == null, "Empty stack snapshot");
        check(!YogItemTag.replace(ItemStack.EMPTY, DataValue.compound(Map.of())), "Empty stack modified");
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
            byte[] document = DataDocument.encode(value, limits);
            check(YogItemTag.replace(stack, DataDocument.decode(document, limits)), "Replace refused");
            check(Arrays.equals(document, DataDocument.encode(YogItemTag.snapshot(stack), limits)), "YData round trip");
            check(Arrays.equals(expected, NbtBinary.writeNetwork(YogItemTag.snapshot(stack))), cells[0]);
            check(stack.getItem() == item && stack.getCount() == 1, "Item identity or count changed");
            if (components) check(stack.getDamageValue() == 7, "Other component changed");
            matched++;
        }
        check(matched == 96, "Incomplete fixture corpus");
        savedRecords(stack);
        var before = DataValue.compound(Map.of("yog", DataValue.compound(Map.of("saved", DataValue.of(new byte[] {1, 2})))));
        check(YogItemTag.replace(stack, before), "Saved record replacement");
        var detached = YogItemTag.snapshot(stack);
        invalidRoot(stack, before);
        text(stack, before);
        check(detached.equals(before), "Snapshot tracks a later mutation");
        check(YogItemTag.replace(stack, DataValue.compound(Map.of())), "Empty compound replacement");
        check(YogItemTag.snapshot(stack).asCompound().isEmpty(), "Old custom fields survived replacement");
        if (components) check(stack.getDamageValue() == 7, "Other component changed on clear");
        System.out.println("ItemTag: " + matched + " exact round trips and mutation checks");
    }
}
