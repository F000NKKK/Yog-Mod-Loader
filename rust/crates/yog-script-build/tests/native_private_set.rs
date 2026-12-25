mod support;
use std::process::Command;
use yog_script_build::native::{NativeSource, lower_project};

const ACCOUNT: &str = r#"
public sealed class Account {
    public i32 Balance { get; private set; } = 1;
    public Account(i32 value) { Balance = value; }
    public void Deposit(i32 amount) { this.Balance += amount; }
    public readonly i32 Read() => Balance;
}
"#;

#[test]
fn private_scalar_property_is_not_writable_from_a_rust_consumer() {
    let code = lower_project(&[NativeSource {
        name: "Account.ys",
        text: ACCOUNT,
    }])
    .unwrap_or_else(|e| panic!("{e:#?}"))
    .code;
    assert!(code.contains("pub fn ys_Balance(&self)"), "{code}");
    assert!(
        !code.contains("pub f_Balance") && !code.contains("pub fn ys_set_"),
        "{code}"
    );
    let dir = std::env::temp_dir().join(format!("yog-private-set-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lib = dir.join("lib.rs");
    std::fs::write(&lib, &code).unwrap();
    let rlib = dir.join("libaccount.rlib");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let compile = Command::new(&rustc)
        .args([
            "--edition=2024",
            "--crate-type=rlib",
            "--crate-name=account",
            "-D",
            "warnings",
        ])
        .arg(&lib)
        .arg("-o")
        .arg(&rlib)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}\n{code}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let main = dir.join("main.rs");
    let exe = dir.join(format!("account{}", std::env::consts::EXE_SUFFIX));
    let run = |source: &str| {
        std::fs::write(&main, source).unwrap();
        Command::new(&rustc)
            .args(["--edition=2024", "-D", "warnings", "--extern"])
            .arg(format!("account={}", rlib.display()))
            .arg(&main)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap()
    };
    let good = run(
        "fn main(){let mut account=account::YsAccount::new(5);account.ys_Deposit(3);assert_eq!(account.ys_Balance(),8);assert_eq!(account.ys_Read(),8);}",
    );
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    assert!(Command::new(&exe).status().unwrap().success());
    let bad = run("fn main(){let mut account=account::YsAccount::new(5);account.f_Balance=9;}");
    assert!(!bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("private"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn private_set_is_not_exposed_in_java_or_script_reflection() {
    let Some(result) = support::run(
        &[("Account.ys", ACCOUNT)],
        r#"((java.util.function.Supplier<String>) () -> {
        try {
            var account = new t.AccountScript.Account(5);
            account.Deposit(3);
            if(account.Balance()!=8 || account.Read()!=8)return "wrong value";
            var setter=t.AccountScript.Account.class.getDeclaredMethod("set_Balance",int.class);
            if(!java.lang.reflect.Modifier.isPrivate(setter.getModifiers()))return "public setter";
            var property=dev.yog.script.Type.Of(t.AccountScript.Account.class).GetProperty("Balance");
            if(property.CanWrite()||!property.CanRead())return "reflection bypass";
            try {t.AccountScript.Account.class.getField("Balance");return "public field";}catch(NoSuchFieldException expected){}
            return "PASS";
        }catch(Throwable failure){return failure.toString();}
    }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "PASS");
}

#[test]
fn explicit_private_set_body_is_used_on_jvm() {
    let src = r#"public sealed class Counter {
        public i32 Count { get; private set { field = Math.Max(value, 0); } } = 3;
        public void Update(i32 value) { Count = value; }
    }"#;
    let Some(result) = support::run(
        &[("Counter.ys", src)],
        r#"((java.util.function.Supplier<Integer>) () -> { var c=new t.CounterScript.Counter(); c.Update(-1); return c.Count(); }).get()"#,
    ) else {
        return;
    };
    assert_eq!(result, "0");
}

#[test]
fn private_set_steps_and_internal_initializer_use_setter_not_storage() {
    let source = r#"public sealed class Counter {
        public i32 Count { get; private set { field = Math.Max(value, 0); } } = 3;
        public static Counter Create() => new Counter() { Count = 5 };
        public i32 Step() {
            let previous = Count++;
            ++this.Count;
            return previous * 100 + Count;
        }
        public readonly i32 Shadow(i32 Count) => Count;
    }"#;
    let Some(result) = support::run_warned(
        &[("Counter.ys", source)],
        r#"((java.util.function.Supplier<Integer>) () -> { var c=t.CounterScript.Counter.Create(); return c.Step()*10+c.Shadow(9); }).get()"#,
        &["YS0013"],
    ) else {
        return;
    };
    assert_eq!(result, "5079");
}
