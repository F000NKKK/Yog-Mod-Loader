package probe;

public final class Provider implements dev.yog.script.YsMod {
    public Provider() {
        System.getProperties().put("yog.test.owner", dev.yog.Generations.current());
    }
}
