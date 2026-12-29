//! Typed discovery of the conventional authored mod entry point.
//! Rust names are emitted only after the actual source passed native checking.
use yog_script_analyze::{
    Checked,
    ast::{Decl, DeclKind, Modifier, Pass, TypeKind},
};
use yog_script_ids::system::{DI_BUILDER, DI_SCOPE, REGISTRY};

pub(super) fn checked(unit: &Checked) -> bool {
    let Some(decl) = super::single_native_type(unit) else {
        return false;
    };
    let DeclKind::Type {
        word, name, body, ..
    } = &decl.kind
    else {
        return false;
    };
    word.text == "class"
        && name.text == "Mod"
        && decl.has(Modifier::Public)
        && unit.types.library_registry()
        && unit.types.library_di_builder()
        && method(body, "ConfigureServices", &[(DI_BUILDER, Pass::Ref)])
        && method(
            body,
            "Register",
            &[(REGISTRY, Pass::Ref), (DI_SCOPE, Pass::In)],
        )
}

fn method(body: &[Decl], expected: &str, params: &[(&str, Pass)]) -> bool {
    let mut methods = body.iter().filter_map(|member| {
        let DeclKind::Method(method) = &member.kind else {
            return None;
        };
        (method.name.text == expected).then_some((member, method))
    });
    let Some((member, method)) = methods.next() else {
        return false;
    };
    methods.next().is_none()
        && member.has(Modifier::Public)
        && member.has(Modifier::Static)
        && !member.has(Modifier::Async)
        && method.generics.is_empty()
        && method.ret.as_ref().is_none_or(|ty| named(ty, "void"))
        && method.params.len() == params.len()
        && method
            .params
            .iter()
            .zip(params)
            .all(|(param, (name, pass))| {
                param.pass.as_ref() == Some(pass) && named(&param.ty, name)
            })
}

fn named(ty: &yog_script_analyze::ast::Type, name: &str) -> bool {
    matches!(&ty.kind, TypeKind::Path { path, args } if path.len() == 1 && path[0].text == name && args.is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::{NativeSource, lower_project};

    const SOURCE: &str = r#"
using Yog;
using System.DependencyInjection;
public sealed class Mod {
    public static void ConfigureServices(ref ContainerBuilder builder) {}
    public static void Register(ref Registry registry, in Scope services) {
        if (services.IsRegistered<i32>()) {
            registry.RegisterMenuEntry("demo", "demo:screen");
        }
    }
}
"#;

    fn compile(
        name: &str,
        text: &str,
    ) -> Result<super::super::RustSource, Vec<yog_data::Diagnostic>> {
        lower_project(&[NativeSource { name, text }])
    }

    #[test]
    fn canonical_root_and_borrowed_authority_are_checked() {
        let output = compile(yog_ids::project::SCRIPT_ROOT, SOURCE).unwrap();
        assert!(output.script_entrypoint());
        assert!(output.requires_sdk() && output.requires_di());
        assert!(output.code.contains("v_registry.register_menu_entry"));
        assert!(
            !compile("src/other/Mod.ys", SOURCE)
                .unwrap()
                .script_entrypoint()
        );
        for body in [
            "let copy = registry;",
            "registry = registry;",
            "let forged = new Registry();",
        ] {
            let invalid = SOURCE.replace(
                "registry.RegisterMenuEntry(\"demo\", \"demo:screen\");",
                body,
            );
            assert!(
                compile(yog_ids::project::SCRIPT_ROOT, &invalid).is_err(),
                "{invalid}"
            );
        }
        let invalid = SOURCE.replace("ref Registry", "in Registry");
        assert!(compile(yog_ids::project::SCRIPT_ROOT, &invalid).is_err());
        let invalid = SOURCE.replace(
            "public static void Register",
            "private static void Register",
        );
        assert!(
            !compile(yog_ids::project::SCRIPT_ROOT, &invalid)
                .unwrap()
                .script_entrypoint()
        );
    }
}
