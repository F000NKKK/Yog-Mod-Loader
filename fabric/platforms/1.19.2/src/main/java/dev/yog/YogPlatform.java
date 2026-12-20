package dev.yog;

import dev.yog.content.blocks.YogInventoryBlockEntity;
import dev.yog.content.blocks.YogInventoryMenu;

import dev.yog.util.YogModInfo;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.fabricmc.fabric.impl.item.group.ItemGroupExtensions;
import net.fabricmc.fabric.api.networking.v1.PacketByteBufs;
import net.fabricmc.fabric.api.networking.v1.PlayerLookup;
import net.fabricmc.fabric.api.networking.v1.ServerPlayNetworking;
import net.fabricmc.fabric.api.screenhandler.v1.ExtendedScreenHandlerFactory;
import net.fabricmc.fabric.api.screenhandler.v1.ExtendedScreenHandlerType;
import net.fabricmc.loader.api.FabricLoader;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.core.NonNullList;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.ItemStack;
import java.util.function.Consumer;
import java.util.function.Supplier;

/**
 * What the shared host code ({@code java-common/mc/<version>}) asks of the
 * loader: Fabric's answers. Every loader's host has a class of this name
 * with these methods.
 */
public final class YogPlatform {
    private YogPlatform() {}

    /** The loader's name, as the pack stager and overlays call it. */
    public static final String LOADER = YogLoader.NAME;

    /** Whether this game is a client (an integrated server's too), not a dedicated server. */
    public static boolean isClient() {
        return net.fabricmc.loader.api.FabricLoader.getInstance().getEnvironmentType() == net.fabricmc.api.EnvType.CLIENT;
    }

    public static Path gameDir() {
        return FabricLoader.getInstance().getGameDir();
    }

    public static boolean isModLoaded(String id) {
        return FabricLoader.getInstance().isModLoaded(id);
    }

    public static List<YogModInfo> mods() {
        List<YogModInfo> out = new ArrayList<>();
        for (var c : FabricLoader.getInstance().getAllMods()) {
            var m = c.getMetadata();
            String authors = m.getAuthors().stream().map(p -> p.getName()).reduce((a, b) -> a + ", " + b).orElse("");
            out.add(new YogModInfo(m.getId(), m.getName(), m.getVersion().getFriendlyString(), authors, m.getDescription()));
        }
        return out;
    }

    /** Whether {@code e} is a part of a bigger entity: Fabric has no multipart entities of its own. */
    public static boolean isPart(Entity e) {
        return false;
    }

    /** A message as the bytes on Yog's channel. */
    static FriendlyByteBuf frame(String channel, byte[] data) {
        FriendlyByteBuf buf = PacketByteBufs.create();
        new YogPayload(channel, data).write(buf);
        return buf;
    }

    public static void sendToClient(ServerPlayer p, String channel, byte[] data) {
        ServerPlayNetworking.send(p, YogPayload.CHANNEL, frame(channel, data));
    }

    /** Raw bytes to everyone who sees {@code e}, and to it if a player. */
    public static void sendToTracking(Entity e, String channel, byte[] data) {
        java.util.Set<ServerPlayer> to = new java.util.LinkedHashSet<>(PlayerLookup.tracking(e));
        if (e instanceof ServerPlayer self) to.add(self);
        for (ServerPlayer p : to) sendToClient(p, channel, data);
    }

    public static void sendToServer(String channel, byte[] data) {
        net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking.send(YogPayload.CHANNEL, frame(channel, data));
    }

    /**
     * Namespace ns's creative tab, titled ns: a new slot in the game's tab
     * array (as Fabric's own builder makes one), holding what fill gives.
     * A dedicated server registers the same items without a creative tab.
     */
    public static CreativeModeTab tab(String ns, Supplier<ItemStack> icon, Consumer<NonNullList<ItemStack>> fill) {
        // Expanding the creative inventory is unnecessary on a dedicated server.
        if (!isClient()) return null;
        ((ItemGroupExtensions) CreativeModeTab.TAB_BUILDING_BLOCKS).fabric_expandArray();
        return new CreativeModeTab(CreativeModeTab.TABS.length - 1, ns + "." + ns) {
            @Override public ItemStack makeIcon() { return icon.get(); }
            @Override public void fillItemList(NonNullList<ItemStack> stacks) { fill.accept(stacks); }
            @Override public Component getDisplayName() { return Component.literal(ns); }
        };
    }

    /** The menu type of the mods' inventories: the inventory's id comes with the screen. */
    public static MenuType<YogInventoryMenu> inventoryMenuType() {
        return new ExtendedScreenHandlerType<>(YogInventoryMenu::createClient);
    }

    /** Opens {@code be}'s inventory for {@code p}, its id sent along. */
    public static void openInventory(ServerPlayer p, YogInventoryBlockEntity be) {
        p.openMenu(new ExtendedScreenHandlerFactory() {
            @Override
            public void writeScreenOpeningData(ServerPlayer player, FriendlyByteBuf buf) {
                buf.writeUtf(be.defId());
            }

            @Override
            public Component getDisplayName() {
                return be.getDisplayName();
            }

            @Override
            public AbstractContainerMenu createMenu(int id, Inventory inv, Player player) {
                return be.createMenu(id, inv, player);
            }
        });
    }
}
