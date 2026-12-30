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
        yog_ids::object_method_address("probe", &cursor.identity, "Dispose():void")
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
fn refuse_aliases_until_declaration_context_is_shared_with_generator() {
    let source = "using Alias = i32; public interface IBox { Alias Get(); }";
    assert!(describe(source, Type::own("IBox")).is_err());
}
