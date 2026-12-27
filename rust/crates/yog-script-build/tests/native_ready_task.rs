//! Real rustc and JVM execute the same ready-task source. Pending or
//! potentially failing work must not be lowered by the ready-only pass.

mod support;

use std::process::Command;
use yog_script_build::native::{NativeSource, lower, lower_project};

const SOURCE: &str = include_str!("fixtures/native_async/ReadyWork.ys");

#[test]
fn ready_tasks_eagerly_complete_and_can_be_read_twice() {
    let code = lower("ReadyWork.ys", SOURCE).unwrap().code;
    let other = SOURCE.replace("ReadyWork", "OtherWork");
    let combined = lower_project(&[
        NativeSource {
            name: "ReadyWork.ys",
            text: SOURCE,
        },
        NativeSource {
            name: "OtherWork.ys",
            text: &other,
        },
    ])
    .unwrap()
    .code;
    assert_eq!(combined.matches("pub struct YogTask<T>").count(), 1);
    assert!(combined.contains("pub struct YsOtherWork"));
    assert!(!code.contains("async fn"));
    assert!(!code.contains("Task::start"));
    assert!(code.contains("let v_alias = v_task.clone();"));
    assert!(code.contains("break 'ys_result"));
    for (index, output) in [code, combined].into_iter().enumerate() {
        let dir = std::env::temp_dir().join(format!("yog-ready-{}-{index}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            format!(
                r#"{output}
fn main() {{
    let task = YsReadyWork::ys_Twice(21);
    assert!(task.is_completed());
    assert!(task.is_completed_successfully());
    assert!(!task.is_faulted());
    assert_eq!(std::mem::size_of::<YogTask<i32>>(), std::mem::size_of::<i32>());
    assert_eq!(std::mem::size_of::<YogTask<i64>>(), std::mem::size_of::<i64>());
    assert_eq!(std::mem::size_of::<YogTask<u8>>(),1);
    for value in 0u8..=255 {{
        let fallback = 255 - value;
        let task = YsReadyWork::ys_ByteChoice(value, fallback, true);
        assert!(task.is_completed_successfully());
        assert_eq!(task.result(), value);
        assert_eq!(task.result(), value);
        assert_eq!(YsReadyWork::ys_ByteChoice(value,fallback,false).result(),fallback);
    }}
    assert_eq!(task.result(), 42);
    assert_eq!(task.result(), 42);
    for (input, early, expected) in [(-10,true,-7),(-10,false,-14),(10,true,30),(10,false,30),(i32::MAX,true,8)] {{
        let branch = YsReadyWork::ys_Branch(input,early);
        assert!(branch.is_completed_successfully());
        assert_eq!(branch.result(), expected);
        assert_eq!(branch.result(), expected);
    }}
    assert_eq!(YsReadyWork::ys_Twice(i32::MAX).result(), -2);
    assert_eq!(YsReadyWork::ys_Mutable(i32::MAX).result(), i32::MIN);
    let task = YsReadyWork::ys_Repeat(5_000_000_000);
    assert!(task.is_completed());
    assert_eq!(task.result(), 10_000_000_000);
    assert_eq!(task.result(), 10_000_000_000);
    assert_eq!(YsReadyWork::ys_Repeat(i64::MAX).result(), -2);
    let work = YsReadyWork::new(8_000_000_000);
    let result = work.ys_ReadTwice();
    assert!(result.is_completed());
    assert_eq!(result.result(), 16_000_000_000);
    assert_eq!(result.result(), 16_000_000_000);
    assert_eq!(work.ys_ReadBranch(true).result(), 8_000_000_000);
    assert_eq!(work.ys_ReadBranch(false).result(), 16_000_000_000);
    assert_eq!(YsReadyWork::ys_Exhaustive(true,true).result(), 1);
    assert_eq!(YsReadyWork::ys_Exhaustive(true,false).result(), 2);
    assert_eq!(YsReadyWork::ys_Exhaustive(false,true).result(), 3);
    for (value,offset,count) in [(i32::MAX,0i64,-1),(7,i64::MAX,32),(-5,9,65),(i32::MIN,i64::MIN,3)] {{
        let combined=i64::from(value.wrapping_add(1)).wrapping_add(offset);
        let expected=if combined>=0 {{ combined.wrapping_shl(count as u32) }} else {{ combined^i64::from(value) }};
        let task=YsReadyWork::ys_Promoted(value,offset,count);
        assert!(task.is_completed_successfully());
        assert_eq!(task.result(),expected);
        assert_eq!(task.result(),expected);
    }}
    for (limit, early, expected) in [(0,true,11),(1,false,15),(2,true,8),(3,false,23)] {{
        let stepped=YsReadyWork::ys_Stepped(limit,early);
        assert!(stepped.is_completed_successfully());
        assert_eq!(stepped.result(),expected);
        assert_eq!(stepped.result(),expected);
    }}
    for (limit,early,expected) in [(0,true,0),(1,false,4),(2,true,5),(10,false,40)] {{
        let looped=YsReadyWork::ys_Loops(limit,early);
        assert_eq!(looped.result(),expected);
        assert_eq!(looped.result(),expected);
    }}
}}
"#
            ),
        )
        .unwrap();
        let binary = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        for options in [&[][..], &["-O"][..]] {
            let build = Command::new(&rustc)
                .args(["--edition=2024", "-D", "warnings"])
                .args(options)
                .arg(&source)
                .arg("-o")
                .arg(&binary)
                .output()
                .unwrap();
            assert!(
                build.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&build.stderr),
                output
            );
            assert!(Command::new(&binary).status().unwrap().success());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn ready_tasks_match_jvm_eager_and_repeated_observation() {
    let Some(result) = support::run(
        &[("ReadyWork.ys", SOURCE)],
        r#"((java.util.function.Supplier<String>) () -> {
        var task = t.ReadyWorkScript.ReadyWork.Twice(21);
        boolean success = task.IsCompletedSuccessfully() && task.Result() == 42 && task.Result() == 42;
        success &= t.ReadyWorkScript.ReadyWork.Twice(Integer.MAX_VALUE).Result() == -2;
        success &= t.ReadyWorkScript.ReadyWork.Mutable(Integer.MAX_VALUE).Result() == Integer.MIN_VALUE;
        for(int value=0;value<=255;value++){
            int fallback=255-value;
            var byteTask=t.ReadyWorkScript.ReadyWork.ByteChoice(value,fallback,true);
            success &= byteTask.IsCompletedSuccessfully() && byteTask.Result()==value && byteTask.Result()==value;
            success &= t.ReadyWorkScript.ReadyWork.ByteChoice(value,fallback,false).Result()==fallback;
        }
        var longTask = t.ReadyWorkScript.ReadyWork.Repeat(5_000_000_000L);
        success &= longTask.IsCompletedSuccessfully() && longTask.Result() == 10_000_000_000L && longTask.Result() == 10_000_000_000L;
        success &= t.ReadyWorkScript.ReadyWork.Repeat(Long.MAX_VALUE).Result() == -2;
        var work = new t.ReadyWorkScript.ReadyWork(8_000_000_000L);
        var read = work.ReadTwice();
        success &= read.IsCompletedSuccessfully() && read.Result() == 16_000_000_000L && read.Result() == 16_000_000_000L;
        success &= t.ReadyWorkScript.ReadyWork.Branch(-10,true).Result() == -7;
        success &= t.ReadyWorkScript.ReadyWork.Branch(-10,false).Result() == -14;
        success &= t.ReadyWorkScript.ReadyWork.Branch(10,true).Result() == 30;
        success &= t.ReadyWorkScript.ReadyWork.Branch(Integer.MAX_VALUE,true).Result() == 8;
        success &= work.ReadBranch(true).Result() == 8_000_000_000L && work.ReadBranch(false).Result() == 16_000_000_000L;
        success &= t.ReadyWorkScript.ReadyWork.Exhaustive(true,true).Result() == 1;
        success &= t.ReadyWorkScript.ReadyWork.Exhaustive(true,false).Result() == 2;
        success &= t.ReadyWorkScript.ReadyWork.Exhaustive(false,true).Result() == 3;
        success &= t.ReadyWorkScript.ReadyWork.Stepped(0,true).Result()==11;
        success &= t.ReadyWorkScript.ReadyWork.Stepped(1,false).Result()==15;
        success &= t.ReadyWorkScript.ReadyWork.Stepped(2,true).Result()==8;
        success &= t.ReadyWorkScript.ReadyWork.Stepped(3,false).Result()==23;
        success &= t.ReadyWorkScript.ReadyWork.Loops(0,true).Result()==0;
        success &= t.ReadyWorkScript.ReadyWork.Loops(1,false).Result()==4;
        success &= t.ReadyWorkScript.ReadyWork.Loops(2,true).Result()==5;
        success &= t.ReadyWorkScript.ReadyWork.Loops(10,false).Result()==40;
        int[] values={Integer.MAX_VALUE,7,-5,Integer.MIN_VALUE};
        long[] offsets={0,Long.MAX_VALUE,9,Long.MIN_VALUE};
        int[] counts={-1,32,65,3};
        for(int i=0;i<values.length;i++){
            long combined=(long)(values[i]+1)+offsets[i];
            long expected=combined>=0?combined<<counts[i]:combined^(long)values[i];
            var promoted=t.ReadyWorkScript.ReadyWork.Promoted(values[i],offsets[i],counts[i]);
            success&=promoted.IsCompletedSuccessfully()&&promoted.Result()==expected&&promoted.Result()==expected;
        }
        return success ? "PASS" : "FAIL";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn ready_only_lowering_refuses_pending_and_faulting_work() {
    for body in [
        "return await Task.Run(() => 1);",
        "if (n < 0) return await Task.FromResult(1 / n); return n;",
        "if (n < 0) { let task = Task.FromResult(n); return await task; } return n;",
        "return await Task.FromResult(1 / n);",
        "return await Task.FromResult(checked(n + 1));",
        "let mut value = n; value += checked(n + 1); return await Task.FromResult(value);",
        "let task = Task.FromResult(n); let mut alias = task; return await alias;",
    ] {
        let source = format!(
            "using System.Threading.Tasks; public sealed class UnsafeWork {{ public static async Task<i32> Run(i32 n) {{ {body} }} }}"
        );
        let diagnostics = lower("UnsafeWork.ys", &source)
            .err()
            .expect("unsupported ready task");
        assert!(
            diagnostics
                .iter()
                .any(|d| d.to_string().contains("native ready task")
                    || d.to_string().contains("native await")
                    || d.to_string().contains("unsupported native scalar type")),
            "{source}: {diagnostics:?}"
        );
    }
    let shadow = "public sealed class Task { public static i32 FromResult(i32 n) => n; }";
    assert!(
        lower_project(&[
            NativeSource {
                name: "Task.ys",
                text: shadow
            },
            NativeSource {
                name: "ReadyWork.ys",
                text: SOURCE
            }
        ])
        .is_err()
    );
}

#[test]
fn scalar_branch_requires_exact_returns_and_complete_paths() {
    for body in [
        "if (n < 0) return 7;",
        "if (n < 0) return 7i64; return n;",
        "if (n < 0) { let local = n; } return local;",
    ] {
        let source = format!(
            "using System.Threading.Tasks; public sealed class UnsafeBranch {{ public static async Task<i32> Run(i32 n) {{ {body} }} }}"
        );
        assert!(lower("UnsafeBranch.ys", &source).is_err(), "{source}");
    }
}

const FLOAT: &str = include_str!("fixtures/native_async/ReadyFloatWork.ys");

#[test]
fn ready_binary32_tasks_keep_payload_and_arithmetic_without_runtime() {
    let code = lower("ReadyFloatWork.ys", FLOAT)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("YogTask<f32>"));
    assert!(!code.contains("yog_script_runtime"));
    let directory = std::env::temp_dir().join(format!("yog-ready-float-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let source = directory.join("main.rs");
    std::fs::write(
        &source,
        format!(
            "{code}\n{}",
            include_str!("fixtures/native_async/ready-float-driver.rs.txt")
        ),
    )
    .unwrap();
    let binary = directory.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&binary).status().unwrap().success());
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn ready_binary32_tasks_match_jvm_ieee_semantics() {
    let Some(result) = support::run(
        &[("ReadyFloatWork.ys", FLOAT)],
        include_str!("fixtures/native_async/ready-float-driver.java.txt"),
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn async_payload_subset_does_not_inherit_other_local_or_provider_types() {
    let unsupported = "using System.Threading.Tasks; public sealed class Work { public static async Task<string> Run(string value) => await Task.FromResult(value); }";
    assert!(lower("Work.ys", unsupported).is_err());
    let byte_provider = "mod Work { [Provide(\"test:byte\")] static u8 Run(u8 value) => value; }";
    assert!(lower("Work.ys", byte_provider).is_err());
    let provider = "mod Work { [Provide(\"test:f32\")] static f32 Run(f32 value) => value; }";
    assert!(lower("Work.ys", provider).is_err());
    let division = "using System.Threading.Tasks; public sealed class Work { public static async Task<i32> Run(i32 value, i32 divisor) => await Task.FromResult(value / divisor); }";
    assert!(lower("Work.ys", division).is_err());
}

#[test]
fn ready_void_tasks_have_zero_sized_results_and_exhaustive_returns() {
    let source = r#"
using System.Threading.Tasks;
public sealed class VoidWork {
    public static async Task Done() {}
    public static async Task Explicit() { return; }
    public static async Task Both(bool flag) { if (flag) { return; } else { return; } }
    public static async Task Early(bool flag) { if (flag) { return; } }
}
"#;
    let code = lower("VoidWork.ys", source).unwrap().code;
    let dir = std::env::temp_dir().join(format!("yog-void-ready-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(&source, format!("{code}\nfn main() {{ assert_eq!(std::mem::size_of::<YogTask<()>>(),0); assert!(YsVoidWork::ys_Done().is_completed_successfully()); assert!(YsVoidWork::ys_Explicit().is_completed_successfully()); for flag in [true,false] {{ assert!(YsVoidWork::ys_Both(flag).is_completed_successfully()); assert!(YsVoidWork::ys_Early(flag).is_completed_successfully()); }} }}")).unwrap();
    let binary = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&binary).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

const READY_CALLS: &str = include_str!("fixtures/native_async/ReadyCalls.ys");

#[test]
fn same_class_ready_calls_need_no_runtime() {
    let code = lower_project(&[NativeSource {
        name: "ReadyCalls.ys",
        text: READY_CALLS,
    }])
    .unwrap()
    .code;
    assert!(!code.contains("::yog_script_runtime"));
    assert!(!code.contains("Task::start"));
    let dir = std::env::temp_dir().join(format!("yog-ready-calls-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(&source, format!("{code}\nfn main() {{ let t=YsReadyCalls::ys_Repeat(9); assert_eq!(t.result(),30); assert_eq!(t.result(),30); assert_eq!(YsReadyCalls::ys_Repeat(i32::MAX).result(),i32::MIN); assert!(YsReadyCalls::ys_Done(1).is_completed_successfully()); }}")).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let output = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn same_class_ready_calls_match_real_jvm() {
    let Some(result) = support::run(
        &[("ReadyCalls.ys", READY_CALLS)],
        r#"((java.util.function.Supplier<String>) () -> {
        var result=t.ReadyCallsScript.ReadyCalls.Repeat(9);
        if(!result.IsCompletedSuccessfully()||result.Result()!=30||result.Result()!=30) return "result";
        if(t.ReadyCallsScript.ReadyCalls.Repeat(Integer.MAX_VALUE).Result()!=Integer.MIN_VALUE)return "wrap";
        var done=t.ReadyCallsScript.ReadyCalls.Done(1);
        done.Wait();
        return done.IsCompletedSuccessfully()?"ok":"void";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}

const ASYNC_MATH: &str = include_str!("fixtures/native_async/AsyncMath.ys");
const ASYNC_CALLER: &str = include_str!("fixtures/native_async/AsyncCaller.ys");

#[test]
fn cross_class_ready_calls_need_no_runtime() {
    let source = [
        NativeSource {
            name: "AsyncMath.ys",
            text: ASYNC_MATH,
        },
        NativeSource {
            name: "AsyncCaller.ys",
            text: ASYNC_CALLER,
        },
    ];
    let code = lower_project(&source)
        .unwrap_or_else(|e| panic!("{e:#?}"))
        .code;
    assert!(code.contains("YsAsyncMath::ys_Next"));
    assert!(!code.contains("::yog_script_runtime"));
    let dir = std::env::temp_dir().join(format!("yog-ready-cross-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("main.rs");
    std::fs::write(&input, format!("{code}\nfn main() {{ let t=YsAsyncCaller::ys_Repeat(9); assert_eq!(t.result(),30); assert_eq!(t.result(),30); assert_eq!(YsAsyncCaller::ys_Repeat(i32::MAX).result(),i32::MIN); assert!(YsAsyncCaller::ys_Done(1).is_completed_successfully()); }}")).unwrap();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for flags in [&[][..], &["-O"][..]] {
        let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
        let built = Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings"])
            .args(flags)
            .arg(&input)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "{}\n{code}",
            String::from_utf8_lossy(&built.stderr)
        );
        assert!(Command::new(&exe).status().unwrap().success());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cross_class_ready_calls_match_real_jvm() {
    let Some(result) = support::run(
        &[
            ("AsyncMath.ys", ASYNC_MATH),
            ("AsyncCaller.ys", ASYNC_CALLER),
        ],
        r#"((java.util.function.Supplier<String>) () -> {
        var result=t.AsyncCallerScript.AsyncCaller.Repeat(9);
        if(!result.IsCompletedSuccessfully()||result.Result()!=30||result.Result()!=30)return "result";
        if(t.AsyncCallerScript.AsyncCaller.Repeat(Integer.MAX_VALUE).Result()!=Integer.MIN_VALUE)return "wrap";
        var done=t.AsyncCallerScript.AsyncCaller.Done(1);done.Wait();return done.IsCompletedSuccessfully()?"ok":"void";
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "ok");
}
