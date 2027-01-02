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
