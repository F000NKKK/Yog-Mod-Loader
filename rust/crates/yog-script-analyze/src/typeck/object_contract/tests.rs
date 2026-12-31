use super::*;

fn describe(source: &str, ty: Type) -> Result<ObjectInterface> {
    let parsed = crate::parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    describe_object_interface("Contract.ys", source, &parsed.file, &[], &ty)
}

#[test]
fn actual_generic_collection_contract_uses_checked_closed_types_and_inheritance() {
    let source = "namespace Probe; public record struct Row(i64 Id, string Name);";
    let row = Type::own("Row");
    let list = describe(source, Type::Own("ICollection".into(), vec![row.clone()])).unwrap();
    assert_eq!(
        list.identity,
        "System.Collections.Generic.ICollection<Probe.Row>"
    );
    let signatures = list
        .members
        .iter()
        .map(ObjectMember::signature)
        .collect::<Vec<_>>();
    assert_eq!(
        signatures,
        vec![
            "Add(Probe.Row):void",
            "Clear():void",
            "Contains(Probe.Row):bool",
            "GetEnumerator():System.Collections.Generic.IEnumerator<Probe.Row>",
            "Remove(Probe.Row):bool",
            "get:Count():i32",
            "get:IsReadOnly():bool"
        ]
    );
    let cursor = describe(source, Type::Own("IEnumerator".into(), vec![row])).unwrap();
    let signatures = cursor
        .members
        .iter()
        .map(ObjectMember::signature)
        .collect::<Vec<_>>();
    assert_eq!(
        signatures,
        vec![
            "Dispose():void",
            "MoveNext():bool",
            "Reset():void",
            "get:Current():Probe.Row"
        ]
    );
    assert_eq!(
        cursor.address("probe", &cursor.members[0]),
        yog_ids::object_method_address(
            "probe",
            &cursor.identity,
            "System.IDisposable::Dispose():void"
        )
    );
}

#[test]
fn actual_user_interfaces_close_overloads_nested_generics_and_accessors() {
    let source = r#"
using System.Collections.Generic;
namespace Probe;
public record struct Row(i64 Id);
public interface IStore<T> {
    T Current { get; set; }
    T this[i32 index] { get; set; }
    T? Next(i32 amount);
    T? Next(i64 amount);
}
public interface IRows : IStore<List<Row>> {}
"#;
    let contract = describe(source, Type::own("IRows")).unwrap();
    assert_eq!(contract.identity, "Probe.IRows");
    assert_eq!(contract.members.len(), 6);
    let signatures = contract
        .members
        .iter()
        .map(ObjectMember::signature)
        .collect::<Vec<_>>();
    assert!(signatures.contains(&"Next(i32):System.Collections.Generic.List<Probe.Row>?".into()));
    assert!(signatures.contains(&"Next(i64):System.Collections.Generic.List<Probe.Row>?".into()));
    assert!(
        signatures.contains(&"get:Current():System.Collections.Generic.List<Probe.Row>".into())
    );
    assert!(
        signatures.contains(&"set:Current(System.Collections.Generic.List<Probe.Row>):void".into())
    );
    assert!(
        signatures
            .contains(&"index:get:get_Item(i32):System.Collections.Generic.List<Probe.Row>".into())
    );
    assert!(signatures.contains(
        &"index:set:set_Item(i32,System.Collections.Generic.List<Probe.Row>):void".into()
    ));
    let routes = contract
        .members
        .iter()
        .map(|member| contract.address("probe", member).unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(routes.len(), contract.members.len());
}

#[test]
fn refuses_open_ambiguous_and_non_interface_contracts() {
    let source = "public interface IBox<T> { T Get(); } public record Row(i32 Id);";
    assert!(
        describe(
            source,
            Type::Own("IBox".into(), vec![Type::Param("T".into())])
        )
        .is_err()
    );
    assert!(describe(source, Type::own("Row")).is_err());
    assert!(
        describe(
            "namespace A { public interface IBox {} } namespace B { public interface IBox {} }",
            Type::own("IBox")
        )
        .is_err()
    );
    assert!(describe("public interface IBox { T Get<T>(); }", Type::own("IBox")).is_err());
    assert!(
        describe(
            "public interface IBox { void Set(ref i32 x); }",
            Type::own("IBox")
        )
        .is_err()
    );
}

#[test]
fn contracts_use_declaration_file_aliases_not_consumer_aliases() {
    let source = r#"
using Value = string;
namespace Consumer;
public interface ILocal { Value Get(); }
i32 Read(Contract.IRemote api, i64 value) { return api.Read(value); }
"#;
    let base = r#"
using Value = i32;
namespace Contract;
public interface IBase<T> { Value Read(T value); }
"#;
    let derived = r#"
using Value = i64;
using Parent = Contract.IBase<Value>;
namespace Contract;
public interface IRemote : Parent { Value Other(); }
"#;
    let file = crate::parse("Consumer.ys", source);
    let base = crate::parse("Base.ys", base);
    let derived = crate::parse("Remote.ys", derived);
    for parsed in [&file, &base, &derived] {
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    }
    let others = &[base.file.decls.as_slice(), derived.file.decls.as_slice()];
    let contract = |ty: &str| {
        describe_object_interface("Consumer.ys", source, &file.file, others, &Type::own(ty))
            .unwrap()
    };
    let remote = contract("IRemote");
    assert_eq!(remote.identity, "Contract.IRemote");
    assert_eq!(
        remote
            .members
            .iter()
            .map(ObjectMember::signature)
            .collect::<Vec<_>>(),
        ["Other():i64", "Read(i64):i32"]
    );
    assert_eq!(contract("ILocal").members[0].signature(), "Get():string");
}

#[test]
fn aliases_do_not_leak_into_a_file_without_them() {
    let source = "using Value = i32; public interface ILocal { Value Get(); }";
    let sibling = crate::parse("Sibling.ys", "public interface IForeign { Value Get(); }");
    let file = crate::parse("Local.ys", source);
    let others = &[sibling.file.decls.as_slice()];
    assert!(
        describe_object_interface(
            "Local.ys",
            source,
            &file.file,
            others,
            &Type::own("IForeign")
        )
        .is_err()
    );
}

#[test]
fn cyclic_alias_is_diagnosed_instead_of_overflowing() {
    let source = "using A = B; using B = A; public interface IBox { A Get(); }";
    let result = describe(source, Type::own("IBox")).unwrap_err();
    assert!(result.contains("cyclic type alias"), "{result}");
}

#[test]
fn same_nominal_name_different_arities_keep_their_own_aliases() {
    let source = "using Value = i32; namespace Probe; public interface IView { Value Get(); }";
    let sibling = crate::parse(
        "Generic.ys",
        "using Value = i64; namespace Probe; public interface IView<T> { Value Get(T item); }",
    );
    let file = crate::parse("Plain.ys", source);
    let others = &[sibling.file.decls.as_slice()];
    let query =
        |ty| describe_object_interface("Plain.ys", source, &file.file, others, &ty).unwrap();
    assert_eq!(
        query(Type::own("IView")).members[0].signature(),
        "Get():i32"
    );
    let generic = query(Type::Own("IView".into(), vec![Type::Bool]));
    assert_eq!(generic.identity, "Probe.IView<bool>");
    assert_eq!(generic.members[0].signature(), "Get(bool):i64");
}

#[test]
fn alias_spelling_cannot_change_a_closed_interface_identity() {
    let alias = "using Entry = (i32, string); public interface IView { Entry Get(); }";
    let direct = "public interface IView { (i32, string) Get(); }";
    let alias = describe(alias, Type::own("IView")).unwrap();
    let direct = describe(direct, Type::own("IView")).unwrap();
    assert_eq!(alias, direct);
}

#[test]
fn separate_inherited_interface_slots_with_same_signature_do_not_collapse() {
    let source = r#"
namespace Probe;
public interface ILeft { i32 Get(); i32 Value { get; } }
public interface IRight { i32 Get(); i32 Value { get; } }
public interface ICombined : ILeft, IRight {}
"#;
    let contract = describe(source, Type::own("ICombined")).unwrap();
    assert_eq!(contract.members.len(), 4);
    let identities = contract
        .members
        .iter()
        .map(ObjectMember::dispatch_signature)
        .collect::<Vec<_>>();
    assert_eq!(
        identities,
        [
            "Probe.ILeft::Get():i32",
            "Probe.IRight::Get():i32",
            "Probe.ILeft::get:Value():i32",
            "Probe.IRight::get:Value():i32",
        ]
    );
    let addresses = contract
        .members
        .iter()
        .map(|member| contract.address("probe", member).unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(addresses.len(), 4);
    let reversed = source.replace("ILeft, IRight", "IRight, ILeft");
    assert_eq!(
        contract,
        describe(&reversed, Type::own("ICombined")).unwrap()
    );
}

#[test]
fn diamond_inheritance_preserves_one_origin_and_distinct_closed_generic_slots() {
    let source = r#"
namespace Probe;
public interface IBase<T> { i32 Ping(); T Read(); }
public interface ILeft : IBase<i32> {}
public interface IRight : IBase<i32> {}
public interface IOther : IBase<i64> {}
public interface ICombined : ILeft, IRight, IOther {}
"#;
    let contract = describe(source, Type::own("ICombined")).unwrap();
    assert_eq!(contract.members.len(), 4);
    let identities = contract
        .members
        .iter()
        .map(ObjectMember::dispatch_signature)
        .collect::<Vec<_>>();
    assert_eq!(
        identities,
        [
            "Probe.IBase<i32>::Ping():i32",
            "Probe.IBase<i64>::Ping():i32",
            "Probe.IBase<i32>::Read():i32",
            "Probe.IBase<i64>::Read():i64",
        ]
    );
    let addresses = contract
        .members
        .iter()
        .map(|member| contract.address("probe", member).unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(addresses.len(), 4);
}

#[test]
fn adding_a_distinct_inherited_slot_does_not_change_existing_address() {
    let source = r#"
namespace Probe;
public interface ILeft { i32 Get(); }
public interface IRight { i32 Get(); }
public interface ICombined : ILeft {}
"#;
    let before = describe(source, Type::own("ICombined")).unwrap();
    let after = describe(
        &source.replace(": ILeft {}", ": ILeft, IRight {}"),
        Type::own("ICombined"),
    )
    .unwrap();
    let original = &before.members[0];
    assert_eq!(
        before.address("provider", original),
        after.address("provider", original)
    );
    assert_ne!(
        after.address("provider", &after.members[0]),
        after.address("provider", &after.members[1])
    );
}

#[test]
fn open_contract_preserves_actual_declared_bases_and_members() {
    let source = r#"
using System.Collections.Generic;
namespace Probe;
public interface IParent<T> { T Get(); }
public interface IChild<T> : IParent<List<T>> { T Current { get; set; } }
"#;
    let file = crate::parse("Contract.ys", source);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let child =
        describe_object_interface_template("Contract.ys", source, &file.file, &[], "IChild", 1)
            .unwrap();
    assert_eq!(child.identity, "Probe.IChild<$0>");
    assert_eq!(child.generics[0].name, "T");
    assert_eq!(
        child.bases,
        ["Probe.IParent<System.Collections.Generic.List<$0>>"]
    );
    assert_eq!(
        child
            .members
            .iter()
            .map(ObjectMember::signature)
            .collect::<Vec<_>>(),
        ["get:Current():$0", "set:Current($0):void"]
    );
    let parent =
        describe_object_interface_template("Contract.ys", source, &file.file, &[], "IParent", 1)
            .unwrap();
    assert_eq!(parent.members[0].signature(), "Get():$0");
    let closed = describe(source, Type::Own("IChild".into(), vec![Type::I32])).unwrap();
    assert!(closed.members.iter().any(|m| m.dispatch_signature() ==
        "Probe.IParent<System.Collections.Generic.List<i32>>::Get():System.Collections.Generic.List<i32>"));
    assert!(
        describe(
            source,
            Type::Own("IChild".into(), vec![Type::Param("$0".into())])
        )
        .is_err()
    );
}

#[test]
fn open_contract_retains_variance_and_constraints() {
    let source = r#"
namespace Probe;
public interface IMarker {}
public interface IValue<out T> where T : class, IMarker { T Get(); }
"#;
    let file = crate::parse("Contract.ys", source);
    assert!(file.problems.is_empty(), "{:?}", file.problems);
    let contract =
        describe_object_interface_template("Contract.ys", source, &file.file, &[], "IValue", 1)
            .unwrap();
    assert_eq!(contract.generics[0].variance, Some(ObjectVariance::Out));
    assert_eq!(contract.generics[0].constraints, ["class", "Probe.IMarker"]);
    assert_eq!(contract.members[0].signature(), "Get():$0");
}

#[test]
fn template_retains_generic_method_scope_and_parameter_passing_without_live_route() {
    let source = r#"
namespace Probe;
public interface IMarker<T> {}
public interface IStore<T> {
    readonly R Convert<R>(in T value, ref R target) where R : class, IMarker<T>;
    T Convert(T value);
    void Take(out T result);
}
"#;
    let parsed = crate::parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    let contract =
        describe_object_interface_template("Contract.ys", source, &parsed.file, &[], "IStore", 1)
            .unwrap();
    let method = &contract.members[0];
    assert_eq!(method.signature(), "Convert<1>(in $0,ref $1):$1");
    let shape = method.declaration.as_ref().unwrap();
    assert!(shape.readonly);
    assert_eq!(shape.passes, [Some(ObjectPass::In), Some(ObjectPass::Ref)]);
    assert_eq!(shape.generics[0].name, "R");
    assert_eq!(
        shape.generics[0].constraints,
        ["class", "Probe.IMarker<$0>"]
    );
    assert_eq!(contract.members[1].signature(), "Convert($0):$0");
    assert_eq!(contract.members[2].signature(), "Take(out $0):void");
    assert!(describe(source, Type::Own("IStore".into(), vec![Type::I32])).is_err());
}

#[test]
fn actual_read_only_set_template_preserves_borrowed_collection_contract() {
    let source = "public record struct Row(i64 Id);";
    let parsed = crate::parse("Contract.ys", source);
    let contract = describe_object_interface_template(
        "Contract.ys",
        source,
        &parsed.file,
        &[],
        "IReadOnlySet",
        1,
    )
    .unwrap();
    let subset = contract
        .members
        .iter()
        .find(|m| m.name == "IsSubsetOf")
        .unwrap();
    assert_eq!(
        subset.signature(),
        "IsSubsetOf(in System.Collections.Generic.IEnumerable<$0>):bool"
    );
    assert!(subset.declaration.as_ref().unwrap().readonly);
}

#[test]
fn template_retains_move_and_variadic_declarations_and_actual_async_collection() {
    let source = r#"
namespace Probe;
public interface IStore<T> {
    void Replace(move T value);
    i32 Count(params T[] values);
    async System.Threading.Tasks.Task<T> Fetch();
}
"#;
    let parsed = crate::parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    let contract =
        describe_object_interface_template("Contract.ys", source, &parsed.file, &[], "IStore", 1)
            .unwrap();
    assert_eq!(contract.members[0].signature(), "Replace(move $0):void");
    assert!(contract.members[1].declaration.as_ref().unwrap().variadic);
    assert_eq!(contract.members[1].signature(), "Count($0[]):i32");
    assert_eq!(
        contract.members[2].signature(),
        "Fetch():System.Threading.Tasks.Task<$0>"
    );
    assert!(
        contract.members[2]
            .declaration
            .as_ref()
            .unwrap()
            .asynchronous
    );
    let async_cursor = describe_object_interface_template(
        "Contract.ys",
        source,
        &parsed.file,
        &[],
        "IAsyncEnumerator",
        1,
    )
    .unwrap();
    assert_eq!(async_cursor.bases, ["System.IAsyncDisposable"]);
    assert!(
        async_cursor
            .members
            .iter()
            .any(|m| m.signature() == "MoveNextAsync():System.Threading.Tasks.Task<bool>")
    );
}

#[test]
fn canonical_identity_rechecks_closed_collection_and_user_types() {
    let source = r#"
namespace Probe;
public record struct Row(i64 Id);
public interface IStore<T> { T Get(); }
public interface IRows : IStore<System.Collections.Generic.List<Row>> {}
"#;
    let parsed = crate::parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    let declarations = &[parsed.file.decls.as_slice()];
    for ty in [
        Type::own("IRows"),
        Type::Own(
            "ICollection".into(),
            vec![Type::Own("List".into(), vec![Type::own("Row")])],
        ),
        Type::Own(
            "IStore".into(),
            vec![Type::Array(
                Box::new(Type::Nullable(Box::new(Type::I32))),
                1,
            )],
        ),
        Type::Own(
            "IStore".into(),
            vec![Type::Array(
                Box::new(Type::Array(Box::new(Type::I32), 2)),
                1,
            )],
        ),
        Type::Own(
            "IStore".into(),
            vec![Type::Tuple(vec![Type::I32, Type::String], vec![None, None])],
        ),
    ] {
        let expected = describe(source, ty).unwrap();
        assert_eq!(
            describe_object_interface_identity(&expected.identity, declarations).unwrap(),
            expected
        );
    }
    for bad in [
        "IRows",
        "Other.IRows",
        "Probe.IStore",
        "Probe.IStore<object>",
        "Probe.IStore<i32>;",
        "Probe.IStore<i32> /* trailing */",
        "Probe.IStore<ref i32>",
        "Probe.Row",
        "Probe.IStore<i32> & Probe.IRows",
    ] {
        assert!(
            describe_object_interface_identity(bad, declarations).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn canonical_identity_checks_constraints_and_rejects_foreign_names() {
    let source = r#"
namespace Probe;
public interface IMarker {}
public interface IValue<T> where T : class, IMarker { T Get(); }
public class Value : IMarker {}
public class Other {}
"#;
    let parsed = crate::parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    let declarations = &[parsed.file.decls.as_slice()];
    let expected = describe(source, Type::Own("IValue".into(), vec![Type::own("Value")])).unwrap();
    assert_eq!(
        describe_object_interface_identity(&expected.identity, declarations).unwrap(),
        expected
    );
    for bad in [
        "Probe.IValue<Probe.Other>",
        "Probe.IValue<i32>",
        "Probe.IValue<Other.Value>",
    ] {
        assert!(
            describe_object_interface_identity(bad, declarations).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn checked_object_slots_match_source_implementations_not_sorted_members() {
    let contract = r#"
namespace Probe;
public interface ILeft<T> {
    T Zed(T value);
    T Read(T value);
}
public interface IRight<T> { T Read(T value); }
public interface ITop : ILeft<i32>, IRight<i32> {}
public interface IMarker {}
"#;
    let implementation = r#"
using Probe;
public sealed class Counter : ITop, IMarker {
    public i32 Zed(i32 value) => value;
    i32 ILeft<i32>.Read(i32 value) => value + 1;
    public i32 Read(i32 value) => value + 2;
}
"#;
    let decls = crate::declarations("Contract.ys", contract, crate::Env::default());
    let others = &[decls.as_slice()];
    let checked = crate::check_in(
        "Counter.ys",
        implementation,
        crate::Env {
            others,
            ..crate::Env::default()
        },
    );
    assert!(
        checked.problems.iter().all(|d| !d.is_error()),
        "{:?}",
        checked.problems
    );
    let parsed = crate::parse("Counter.ys", implementation);
    let class = describe_object_class_slots(
        "Counter.ys",
        implementation,
        &parsed.file,
        others,
        "Counter",
    )
    .unwrap();
    assert_eq!(class.identity, "Counter");
    assert_eq!(
        class
            .templates
            .iter()
            .map(|t| t.identity.as_str())
            .collect::<Vec<_>>(),
        [
            "Probe.ILeft<$0>",
            "Probe.IMarker",
            "Probe.IRight<$0>",
            "Probe.ITop"
        ]
    );
    assert_eq!(
        class
            .views
            .iter()
            .map(|view| view.identity.as_str())
            .collect::<Vec<_>>(),
        [
            "Probe.ILeft<i32>",
            "Probe.IMarker",
            "Probe.IRight<i32>",
            "Probe.ITop"
        ]
    );
    let plan = describe_object_interface_slots("Probe.ITop", others).unwrap();
    assert_eq!(class.views.last(), Some(&plan));
    let metadata = describe_object_interface_identity("Probe.ITop", others).unwrap();
    assert_eq!(plan.identity, metadata.identity);
    assert_eq!(
        plan.methods
            .iter()
            .map(|m| m.member.clone())
            .collect::<Vec<_>>(),
        metadata.members
    );
    assert_eq!(plan.methods.len(), 3);
    for (wire, implementation_index, declaration_index) in [
        ("Probe.ILeft<i32>::Read(i32):i32", 1, 1),
        ("Probe.IRight<i32>::Read(i32):i32", 2, 0),
        ("Probe.ILeft<i32>::Zed(i32):i32", 0, 0),
    ] {
        let binding = plan
            .methods
            .iter()
            .find(|m| m.member.dispatch_signature() == wire)
            .unwrap();
        assert_eq!(binding.declaration.declaration_index, declaration_index);
        assert_eq!(
            checked
                .types
                .interface_method("Counter", 0, implementation_index),
            Some(&binding.closed)
        );
    }
    assert!(
        describe_object_interface_slots("Probe.IMarker", others)
            .unwrap()
            .methods
            .is_empty()
    );
    assert!(describe_object_interface_slots("ITop", others).is_err());
}

#[test]
fn method_projection_does_not_invent_slots_for_accessors_or_sdk_interfaces() {
    let decls = crate::declarations(
        "Contract.ys",
        "public interface IProperty { i32 Count { get; } }",
        crate::Env::default(),
    );
    let others = &[decls.as_slice()];
    assert_eq!(
        describe_object_interface_identity("IProperty", others)
            .unwrap()
            .members
            .len(),
        1
    );
    assert!(describe_object_interface_slots("IProperty", others).is_err());
    let collection = "System.Collections.Generic.ICollection<i32>";
    assert!(
        !describe_object_interface_identity(collection, others)
            .unwrap()
            .members
            .is_empty()
    );
    assert!(describe_object_interface_slots(collection, others).is_err());
}

#[test]
fn object_templates_include_transitive_references_without_granting_views() {
    let contract = r#"
namespace Probe;
public interface ILeaf<T> { T Get(); }
public interface IArgument {}
public interface IConstraint {}
public interface IProperty {}
public interface IBranch<T> {
    ILeaf<T>? GetLeaf();
    IBranch<T[]>? Next();
    IProperty Property { get; }
    R Convert<R>(R value) where R : IConstraint;
}
public interface IUnused {}
public interface ITransfer<T> {
    void Accept(IBranch<T>[] values);
}
"#;
    let implementation = r#"
using Probe;
public sealed class Transfer : ITransfer<IArgument> {
    public void Accept(IBranch<IArgument>[] values) {}
}
"#;
    let decls = crate::declarations("Contract.ys", contract, crate::Env::default());
    let others = &[decls.as_slice()];
    let parsed = crate::parse("Transfer.ys", implementation);
    let class = describe_object_class_slots(
        "Transfer.ys",
        implementation,
        &parsed.file,
        others,
        "Transfer",
    )
    .unwrap();
    assert_eq!(
        class
            .templates
            .iter()
            .map(|t| t.identity.as_str())
            .collect::<Vec<_>>(),
        [
            "Probe.IArgument",
            "Probe.IBranch<$0>",
            "Probe.IConstraint",
            "Probe.ILeaf<$0>",
            "Probe.IProperty",
            "Probe.ITransfer<$0>"
        ]
    );
    assert_eq!(
        class
            .views
            .iter()
            .map(|v| v.identity.as_str())
            .collect::<Vec<_>>(),
        ["Probe.ITransfer<Probe.IArgument>"]
    );
    let branch = &class.templates[1];
    assert!(
        branch
            .members
            .iter()
            .any(|m| m.result == "Probe.IBranch<$0[]>?")
    );
    assert!(
        branch
            .members
            .iter()
            .any(|m| m.result == "Probe.ILeaf<$0>?")
    );
}

#[test]
fn closed_input_slots_keep_declaring_interface_and_pass_mode() {
    let source = r#"
namespace Probe;
public interface IArg {}
public interface IConsumer<T> {
    readonly i32 Read(in T value);
    i32 ReadValue(T value);
}
public interface IChild : IConsumer<IArg> {}
"#;
    let contract = describe(source, Type::own("IChild")).unwrap();
    let member = contract.members.iter().find(|m| m.name == "Read").unwrap();
    assert_eq!(
        member.dispatch_signature(),
        "Probe.IConsumer<Probe.IArg>::Read(in Probe.IArg):i32"
    );
    assert!(member.is_closed_slot());
    assert_eq!(
        member.declaration.as_ref().unwrap().passes,
        [Some(ObjectPass::In)]
    );
    assert!(member.declaration.as_ref().unwrap().readonly);
    assert!(contract.address("probe", member).is_some());
    let decls = crate::declarations("Contract.ys", source, crate::Env::default());
    let plan = describe_object_interface_slots("Probe.IChild", &[decls.as_slice()]).unwrap();
    let slot = plan
        .methods
        .iter()
        .find(|m| m.member.name == "Read")
        .unwrap();
    assert_eq!(&slot.member, member);
    assert_eq!(slot.closed.passes, [Some(ast::Pass::In)]);
    assert!(slot.readonly);
}
