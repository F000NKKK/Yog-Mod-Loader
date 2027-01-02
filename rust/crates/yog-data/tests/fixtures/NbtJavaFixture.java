// Independent wire fixture using the Java Edition binary tag layout and
// java.io.DataOutputStream, including its modified UTF-8 string encoding.
import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.HexFormat;

final class NbtJavaFixture {
    private static void tag(DataOutputStream out, int type, String key) throws IOException {
        out.writeByte(type);
        out.writeUTF(key);
    }

    public static void main(String[] args) throws IOException {
        var bytes = new ByteArrayOutputStream();
        try (var out = new DataOutputStream(bytes)) {
            tag(out, 10, "root🌍");
            tag(out, 1, "byte");
            out.writeByte(Byte.MIN_VALUE);
            tag(out, 7, "bytes");
            out.writeInt(3);
            out.write(new byte[] { Byte.MIN_VALUE, 0, Byte.MAX_VALUE });
            tag(out, 6, "double");
            out.writeDouble(Double.POSITIVE_INFINITY);
            tag(out, 9, "empty");
            out.writeByte(10);
            out.writeInt(0);
            tag(out, 5, "float");
            out.writeFloat(-0.0f);
            tag(out, 3, "int");
            out.writeInt(Integer.MIN_VALUE);
            tag(out, 11, "ints");
            out.writeInt(3);
            out.writeInt(Integer.MIN_VALUE);
            out.writeInt(0);
            out.writeInt(Integer.MAX_VALUE);
            tag(out, 9, "list");
            out.writeByte(2);
            out.writeInt(2);
            out.writeShort(1);
            out.writeShort(-2);
            tag(out, 4, "long");
            out.writeLong(Long.MAX_VALUE);
            tag(out, 12, "longs");
            out.writeInt(3);
            out.writeLong(Long.MIN_VALUE);
            out.writeLong(0);
            out.writeLong(Long.MAX_VALUE);
            tag(out, 10, "nested");
            tag(out, 6, "x");
            out.writeDouble(-1.25);
            out.writeByte(0);
            tag(out, 2, "short");
            out.writeShort(Short.MIN_VALUE);
            tag(out, 8, "string");
            out.writeUTF("a\0é玩家🌍");
            out.writeByte(0);
        }
        System.out.println(HexFormat.of().formatHex(bytes.toByteArray()));
    }
}
