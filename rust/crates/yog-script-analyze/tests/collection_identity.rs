//! Collection lowering must never classify an authored namesake as the library.
use yog_script_analyze::{CollectionKind, Type, check};

#[test]
fn library_collection_identity_is_lost_on_shadowing() {
    let list_type = Type::Own("List".into(), vec![Type::I32]);
    let view_type = Type::Own("IReadOnlyList".into(), vec![Type::I32]);
    let ordinary = check("Plain.ys", "public sealed class Plain {}");
    assert_eq!(
        ordinary.types.collections().checked(&list_type),
        Some((CollectionKind::List, &Type::I32))
    );
    assert_eq!(
        ordinary.types.collections().checked(&view_type),
        Some((CollectionKind::ReadOnlyList, &Type::I32))
    );
    let shadowed = check(
        "Shadow.ys",
        "public sealed class List<T> {} public interface IReadOnlyList<T> {}",
    );
    assert_eq!(shadowed.types.collections().checked(&list_type), None);
    assert_eq!(shadowed.types.collections().checked(&view_type), None);
}
