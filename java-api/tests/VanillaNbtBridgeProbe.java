package dev.yog;

import dev.yog.data.DataLimits;
import dev.yog.data.NbtBinary;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInput;
import java.io.DataInputStream;
import java.io.DataOutput;
import java.io.DataOutputStream;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HexFormat;

/**
 * Opt-in compatibility probe against an actual Minecraft server's NbtIo.
 * No game bootstrap, Minecraft dependency, or reflection goes into the SDK.
 * Arguments name the three host classes and their mapped methods, followed by
 * the shared corpus path; run with the server and its bundled libraries.
 */
public final class VanillaNbtBridgeProbe {
    private static final long HOST_QUOTA = 64L * 1024 * 1024;
    private static final int VALID_CORPUS = 96;

    private record Host(Method read, Method write, Class<?> accounter, String factory) {
        static Host from(String[] args) throws ReflectiveOperationException {
            var io = Class.forName(args[0]);
            var compound = Class.forName(args[1]);
            var accounter = Class.forName(args[2]);
            return new Host(io.getMethod(args[3], DataInput.class, accounter),
                    io.getMethod(args[4], compound, DataOutput.class), accounter, args[5]);
        }

        Object budget() throws ReflectiveOperationException {
            return factory.equals("ctor")
                    ? accounter.getConstructor(long.class).newInstance(HOST_QUOTA)
                    : accounter.getMethod(factory, long.class).invoke(null, HOST_QUOTA);
        }

        byte[] roundTrip(byte[] bytes) throws Exception {
            var input = new DataInputStream(new ByteArrayInputStream(bytes));
            Object compound = read.invoke(null, input, budget());
            if (input.available() != 0) throw new AssertionError("Trailing Minecraft input");
            var buffer = new ByteArrayOutputStream();
            write.invoke(null, compound, new DataOutputStream(buffer));
            return buffer.toByteArray();
        }
    }

    private VanillaNbtBridgeProbe() {}

    public static void main(String[] args) throws Exception {
        var host = Host.from(args);
        var limits = DataLimits.defaults();
        var hex = HexFormat.of();
        int matched = 0;
        for (String line : Files.readAllLines(Path.of(args[6]))) {
            var cells = line.split("\t", 2);
            if (cells[1].equals("ERROR")) continue;
            byte[] expected = hex.parseHex(cells[1]);
            var snapshot = NbtBinary.readNetwork(expected, limits);
            var named = NbtBinary.writeNamed(new NbtBinary.Named("", snapshot));
            var actual = NbtBinary.readNamed(host.roundTrip(named), limits);
            // Vanilla's map order is not the canonical order of the SDK.
            if (!actual.name().isEmpty() || !Arrays.equals(expected, NbtBinary.writeNetwork(actual.value()))) {
                throw new AssertionError("Minecraft changed the typed value: " + cells[0]);
            }
            matched++;
        }
        if (matched != VALID_CORPUS) throw new AssertionError("Incomplete corpus: " + matched);
        System.out.println("Vanilla NBT bridge: " + matched + " exact round trips");
    }
}
