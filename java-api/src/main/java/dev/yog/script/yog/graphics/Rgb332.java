package dev.yog.script.yog.graphics;

/** RGB332 channels expanded without quantization, matching yog-graphics. */
public final class Rgb332 {
    private static final float CHANNEL_MAX = 255.0f;

    private Rgb332() {}

    public static float Red(int packed) {
        return ((packed >>> 5) & 7) * CHANNEL_MAX / 7.0f;
    }

    public static float Green(int packed) {
        return ((packed >>> 2) & 7) * CHANNEL_MAX / 7.0f;
    }

    public static float Blue(int packed) {
        return (packed & 3) * CHANNEL_MAX / 3.0f;
    }
}
