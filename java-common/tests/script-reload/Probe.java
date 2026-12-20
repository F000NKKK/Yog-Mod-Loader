import dev.yog.Generations;
import dev.yog.script.YsMods;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

public final class Probe {
    private static void require(boolean ok, String message) {
        if (!ok) throw new AssertionError(message);
    }

    private static Path archive(Path path, String entry, Path provider) throws Exception {
        try (var zip = new ZipOutputStream(Files.newOutputStream(path))) {
            zip.putNextEntry(new ZipEntry(entry));
            Files.copy(provider, zip);
            zip.closeEntry();
        }
        return path;
    }

    public static void main(String[] args) throws Exception {
        var temp = Path.of(args[0]);
        var provider = Path.of(args[1]);
        var valid = archive(temp.resolve("valid.yog"), "scripts/1.20.1/mod.jar", provider);
        var wrong = archive(temp.resolve("wrong.yog"), "scripts/1.21.1/mod.jar", provider);
        var corrupt = Files.writeString(temp.resolve("broken.yog"), "not a ZIP");

        // No Minecraft JNI bus in this test: seed the game version without
        // subscribing server ticks. Exercise the real Java reload entry.
        var folder = YsMods.class.getDeclaredField("folder");
        folder.setAccessible(true);
        folder.set(null, "scripts/1.20.1/");
        require(YsMods.reload("baseline", valid.toString()), "initial provider failed");
        Object owner = System.getProperties().get("yog.test.owner");
        require(owner != null, "provider constructor did not run");
        require(!YsMods.reload("baseline", wrong.toString()), "wrong game version accepted");
        require(!YsMods.reload("baseline", corrupt.toString()), "invalid ZIP accepted");
        require(!Generations.retired(owner), "invalid candidate retired the active generation");
        require(owner == System.getProperties().get("yog.test.owner"), "invalid candidate changed owner");
        require(YsMods.reload("baseline", valid.toString()), "valid replacement rejected");
        require(Generations.retired(owner), "valid replacement did not retire the old generation");
        require(owner != System.getProperties().get("yog.test.owner"), "replacement did not start");
        require(YsMods.reload("native-only", wrong.toString()), "no-script package rejected");
    }
}
