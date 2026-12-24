//! Real JVM execution of the same checkpoint that is lowered to native Rust.
mod support;

#[test]
fn checkpoint_matches_native_on_jvm() {
    let source = include_str!("fixtures/native_collections/Checkpoint.ys");
    let Some(result) = support::run(
        &[("Checkpoint.ys", source)],
        r#"((java.util.function.Supplier<String>) () -> {
        var first = new t.CheckpointScript.Checkpoint();
        var second = new t.CheckpointScript.Checkpoint();
        int[] input = {9,8};
        var third = new t.CheckpointScript.Checkpoint(input);
        input[0] = 777;
        boolean ok = first.Complete() && second.Complete() && java.util.Arrays.equals(third.Detach(),new int[]{9,8});
        int[] words = {3,4};
        first.WriteArray(words);
        words[0] = 9;
        first.Write(8);
        first.ReplaceWord(2,7);
        int[] detached = first.Detach();
        detached[1] = 99;
        ok &= java.util.Arrays.equals(first.Detach(),new int[]{2,3,7,8}) && second.Detach().length == 0;
        ok &= first.Match(2) && first.Read() == 3 && first.Read() == 7 && first.Read() == 8;
        ok &= first.Complete() && first.Read() == 0 && !first.Complete();
        first.Rewind();
        ok &= first.Read() == 2;
        return ok ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}
