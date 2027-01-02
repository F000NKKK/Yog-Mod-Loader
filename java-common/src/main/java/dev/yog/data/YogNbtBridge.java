package dev.yog.data;

import dev.yog.data.nbt.NbtBinary;
import dev.yog.data.nbt.NbtValue;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.Map;

/** The host's compound boundary; no Minecraft types escape into the SDK. */
public final class YogNbtBridge {
    private static final NbtBinary.Limits LIMITS = NbtBinary.Limits.defaults();
    private YogNbtBridge() {}

    /** Copy a game compound into the immutable SDK value tree. */
    public static NbtValue snapshot(CompoundTag tag) throws IOException {
        var buffer = new ByteArrayOutputStream();
        NbtIo.write(tag, new DataOutputStream(buffer));
        return NbtBinary.readNamed(buffer.toByteArray(), LIMITS).value();
    }

    /** Decode only the requested field, not the unrelated data on the stack. */
    static NbtValue field(CompoundTag root, String namespace, String key) throws IOException {
        if (!(root.get(namespace) instanceof CompoundTag group)) return null;
        var field = group.get(key);
        if (field == null) return null;
        var single = new CompoundTag();
        single.put(key, field);
        return snapshot(single).field(key);
    }

    /** The caller owns root. Decode before changing it, retaining all unrelated fields. */
    static void putField(CompoundTag root, String namespace, String key, NbtValue value) throws IOException {
        var single = materialize(NbtValue.compound(Map.of(key, value)));
        var group = root.get(namespace) instanceof CompoundTag existing ? existing : new CompoundTag();
        group.put(key, single.get(key));
        root.put(namespace, group);
    }

    /** Materialize a new game compound before mutating any game state. */
    public static CompoundTag materialize(NbtValue value) throws IOException {
        byte[] bytes = NbtBinary.writeNamed(new NbtBinary.Named("", value));
        if (bytes.length > LIMITS.maxBytes()) throw new IOException("NBT byte limit");
        var input = new DataInputStream(new ByteArrayInputStream(bytes));
        var tag = NbtIo.read(input, MinecraftNbt.budget(LIMITS.maxBytes()));
        if (input.available() != 0) throw new IOException("Trailing NBT input");
        return tag;
    }
}
