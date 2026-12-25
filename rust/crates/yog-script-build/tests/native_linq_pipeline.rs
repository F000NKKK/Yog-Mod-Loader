use std::process::Command;

use yog_script_build::native::lower;

const SOURCE: &str = include_str!("fixtures/native_linq_pipeline/PrimitiveQueries.ys");

#[test]
fn checked_primitive_pipeline_uses_one_traversal_and_matches_reference() {
    let code = lower("PrimitiveQueries.ys", SOURCE)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains(".iter().copied().filter("), "{code}");
    assert!(code.contains(".map("), "{code}");
    assert!(code.contains(".len() <= i32::MAX as usize"));
    assert!(code.contains(".fold(0i32, |count, _| count.wrapping_add(1))"));
    assert!(code.contains("i32::try_from(ys_iter.count())"));

    assert_eq!(code.matches(".collect::<Vec<_>>()").count(), 7, "{code}");
    let dir = std::env::temp_dir().join(format!("yog-native-pipeline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("probe.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/rust_driver.txt")
        ),
    )
    .unwrap();
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn refuses_effectful_fallible_or_escaping_pipelines() {
    for source in [
        "public readonly i32 Count(in i32[] a, i32 divisor) => a.Select(x => x / divisor).Count();",
        "public readonly i64 Count(in i64[] a, i32 divisor) => a.Select(x => x / divisor).LongCount();",
        "public readonly i64 Count(in i64[] a, i32 delta) => a.Select(x => checked(x + delta)).LongCount();",
        "public readonly i32 Count(in i32[] a) => a.Select(x => a[x]).Count();",
        "public readonly i32 Count(in i32[] a) => a.Count((x, i) => x > i);",
        "public readonly i32 Count(in i32[] a) => a.Where((x, i) => i > 0).Count();",
        "public readonly i32 Count(in i32[] a) { let query = a.Where(x => x > 0); return query.Count(); }",
        "public readonly i32 Count(in i32[] a) => a.Select(x => checked(x + 1)).Count();",
        "public readonly i32 Count(in i32[] a) => a.Count(x => { return x > 0; });",
        "public readonly i32 Count(in i32[] a) => a.Select(x => x / 0).Count();",
        "public readonly i32 Count(in i32[] a) => a.Select(x => x + a[0]).Count();",
        "public readonly i32 Sum(in i32[] a, i32 divisor) => a.Sum(x => x / divisor);",
        "public readonly f64 Average(in i32[] a, i32 divisor) => a.Average(x => x / divisor);",
        "public readonly i32 Min(in i32[] a) => a.Min(x => a[x]);",
        "public readonly i32 Max(in i32[] a) => a.Max(x => { return x; });",
        "public readonly bool All(in i32[] a) => a.All(x => a[x] > 0);",
        "public readonly i32 First(in i32[] a) => a.First(x => { return x > 0; });",
        "public readonly i32 Last(in i32[] a) => a.Last(x => { return x > 0; });",
        "public readonly i32 Single(in i32[] a, i32 divisor) => a.Single(x => x / divisor > 0);",
        "public readonly i32 Last(in i32[] a, i32 divisor) => a.Last(x => x / divisor > 0);",
        "public readonly i32 Count(in i32[] a) => a.TakeLast(a[0]).Count();",
        "public readonly i32 Count(in i32[] a) => a.Where(x => x > 0).TakeLast(2).Count();",
        "public readonly i32 Count(in i32[] a) => a.Where(x => x > 0).Reverse().Count();",
        "public readonly i32 Count(in i32[] a) => a.Take(a[0]).Count();",
        "public readonly i32 Count(in i32[] a, i32 divisor) => a.Skip(1 / divisor).Count();",
        "public readonly i32 Count(in i32[] a) => a.TakeWhile(x => { return x > 0; }).Count();",
        "public readonly i32 Default(in i32[] a, i32 d) => a.Where(x => x / d > 0).ElementAtOrDefault(0) ?? 0;",
        "public readonly i32 Default(in i32[] a, i32 d) => a.ElementAtOrDefault(1 / d) ?? 0;",
        "public readonly i32? Default(in i32[] a) => a.ElementAtOrDefault(0);",
        "public readonly i32? Default(in i32[] a) => a.FirstOrDefault();",
        "public readonly i32? Default(in i32[] a) => a.LastOrDefault();",
        "public readonly i32? Default(in i32[] a) => a.SingleOrDefault();",
        "public readonly i32 Default(in i32[] a, i32 d) => a.FirstOrDefault(x => x / d > 0) ?? 0;",
        "public readonly i32 Default(in i32[] a, i32 d) => a.LastOrDefault(x => x / d > 0) ?? 0;",
        "public readonly i32 Default(in i32[] a, i32 d) => a.SingleOrDefault(x => x / d > 0) ?? 0;",
        "public readonly bool Contains(in i32[] a, i32 d) => a.Where(x => x / d > 0).Contains(2);",
        "public readonly bool Contains(in i32[] a, i32 d) => a.Contains(1 / d);",
    ] {
        let code = format!("using System.Linq; public sealed class Queries {{ {source} }}");
        assert!(lower("Queries.ys", &code).is_err(), "{source}");
    }
}

#[test]
fn checked_terminals_preserve_order_overflow_and_empty_sequences() {
    let code = lower(
        "PrimitiveTerminals.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveTerminals.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains(".all("));
    assert!(code.contains(".next().expect("));
    assert!(code.contains("let mut ys_sum = 0i32;"));
    assert!(code.contains("let mut ys_sum = 0i64;"));
    assert!(code.contains("ys_sum.checked_add(ys_item)"));
    assert!(code.contains("let mut ys_sum = 0.0f32;"));
    assert!(code.contains("let mut ys_sum = 0.0f64;"));
    assert!(code.contains("ys_sum += ys_item;"));
    assert!(!code.contains(".collect::<Vec<_>>()"));
    let directory =
        std::env::temp_dir().join(format!("yog-native-terminals-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/terminals_rust_driver.txt")
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = Command::new(&executable).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_windows_preserve_order_and_bounded_counts() {
    let code = lower(
        "PrimitiveWindows.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveWindows.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("ys_window"));
    assert!(code.contains(".to_vec()"));
    assert!(code.contains(".take_while("));
    assert!(code.contains(".skip_while("));
    assert!(code.contains(".try_fold("));
    let directory = std::env::temp_dir().join(format!("yog-native-windows-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/windows_rust_driver.txt")
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = Command::new(&executable).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_tails_and_reversal_preserve_contiguous_order() {
    let code = lower(
        "PrimitiveTails.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveTails.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("ys_window.len()-ys_count"));
    assert!(code.contains(".rev().copied()"));
    assert!(code.contains(".last().expect("));
    let directory = std::env::temp_dir().join(format!("yog-native-tails-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/tails_rust_driver.txt")
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = Command::new(&executable).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_extrema_and_average_preserve_natural_order_and_compensation() {
    let code = lower(
        "PrimitiveExtrema.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveExtrema.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains(".min().expect(") && code.contains(".max().expect("));
    assert!(code.contains(".is_sign_negative()"));
    assert!(code.contains("ys_error = (ys_next - ys_sum) - ys_delta;"));
    assert!(code.contains("ys_total.is_nan() && ys_simple.is_infinite()"));
    assert!(!code.contains(".collect::<Vec<_>>()"));
    let directory = std::env::temp_dir().join(format!("yog-native-extrema-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/extrema_rust_driver.txt")
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = Command::new(&executable).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_single_preserves_cardinality_and_fused_pipeline() {
    let code = lower(
        "PrimitiveSingle.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveSingle.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("the sequence has more than one item"));
    assert!(code.contains("ys_iter.next().is_none()"));
    assert!(!code.contains(".collect::<Vec<_>>()"));
    let directory = std::env::temp_dir().join(format!("yog-native-single-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/single_rust_driver.txt")
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = Command::new(&executable).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_element_at_preserves_index_and_fused_pipeline() {
    let code = lower(
        "PrimitiveElementAt.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveElementAt.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("the sequence has no items"));
    assert!(code.contains(".nth(ys_index)"));
    assert!(!code.contains(".collect::<Vec<_>>()"));
    let directory =
        std::env::temp_dir().join(format!("yog-native-element-at-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/element_at_rust_driver.txt")
        ),
    )
    .unwrap();
    let executable = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let result = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let output = Command::new(&executable).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_default_index_consumes_nullable_inline_without_new_abi() {
    let code = lower(
        "PrimitiveDefaultIndex.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveDefaultIndex.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains(".get(ys_index).copied()"), "{code}");
    assert!(code.contains(".nth(ys_index)"), "{code}");
    assert!(!code.contains(".collect::<Vec<_>>()"), "{code}");
    let directory = std::env::temp_dir().join(format!("yog-default-index-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/default_index_rust_driver.txt")
        ),
    )
    .unwrap();
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_default_terminals_preserve_nullable_and_cardinality() {
    let code = lower(
        "PrimitiveDefaultTerminal.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveDefaultTerminal.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains(".first().copied()"), "{code}");
    assert!(code.contains(".last().copied()"), "{code}");
    assert!(
        code.contains("ys_one.is_none() || ys_iter.next().is_none()"),
        "{code}"
    );
    assert!(!code.contains(".collect::<Vec<_>>()"), "{code}");
    let directory =
        std::env::temp_dir().join(format!("yog-default-terminal-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/default_terminal_rust_driver.txt")
        ),
    )
    .unwrap();
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn checked_contains_preserves_boxed_equality_without_materialization() {
    let code = lower(
        "PrimitiveContains.ys",
        include_str!("fixtures/native_linq_pipeline/PrimitiveContains.ys"),
    )
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains(".contains(&("), "{code}");
    assert!(code.contains("ys_needle.is_nan()"), "{code}");
    assert!(code.contains(".any(|item|"), "{code}");
    assert!(!code.contains(".collect::<Vec<_>>()"), "{code}");
    let directory = std::env::temp_dir().join(format!("yog-contains-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let input = directory.join("main.rs");
    std::fs::write(
        &input,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_linq_pipeline/contains_rust_driver.txt")
        ),
    )
    .unwrap();
    let exe = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    for flags in [&[][..], &["-O"][..]] {
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = Command::new(rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let output = Command::new(&exe).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}
