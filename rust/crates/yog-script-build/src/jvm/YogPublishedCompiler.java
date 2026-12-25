// The selected JDK compiles this small source launcher through Java's
// standard source-file mode. javac reads the actual published .g.java paths.
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.io.IOException;
import java.io.DataInputStream;
import java.util.ArrayList;
import java.util.Arrays;
import javax.tools.JavaFileObject;
import javax.tools.SimpleJavaFileObject;
import javax.tools.ToolProvider;

public final class YogPublishedCompiler {
    private static final class PublishedSource extends SimpleJavaFileObject {
        private final Path path;
        private final String content;

        PublishedSource(String name, Path path, byte[] expected) throws Exception {
            super(new URI("yog", null, "/" + name + ".java", null), Kind.SOURCE);
            this.path = path;
            byte[] bytes = Files.readAllBytes(path);
            if (!Arrays.equals(bytes, expected))
                throw new IOException("generated Java changed after publication: " + path);
            this.content = new String(bytes, StandardCharsets.UTF_8);
        }

        @Override public CharSequence getCharContent(boolean ignoreEncodingErrors) {
            return content;
        }

        @Override public String getName() {
            return path.toString();
        }
    }

    public static void main(String[] args) throws Exception {
        String[] entries = Files.readString(Path.of(args[0]), StandardCharsets.UTF_8).split("\u0000", -1);
        if (entries.length % 2 != 1 || !entries[entries.length - 1].isEmpty())
            throw new IOException("invalid published Java source list");
        var sources = new ArrayList<JavaFileObject>();
        try (var input = new DataInputStream(System.in)) {
            for (int i = 0; i + 1 < entries.length; i += 2) {
                int length = input.readInt();
                byte[] expected = input.readNBytes(length);
                if (expected.length != length) throw new IOException("incomplete generated snapshot");
                sources.add(new PublishedSource(entries[i], Path.of(entries[i + 1]), expected));
            }
        }
        var compiler = ToolProvider.getSystemJavaCompiler();
        if (compiler == null) throw new IOException("a JDK with the Java compiler is required");
        try (var manager = compiler.getStandardFileManager(null, null, StandardCharsets.UTF_8)) {
            boolean ok = compiler.getTask(null, manager, null,
                Arrays.asList(args).subList(1, args.length), null, sources).call();
            if (!ok) System.exit(1);
        }
    }
}
