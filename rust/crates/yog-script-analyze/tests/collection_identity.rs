//! Collection lowering must never classify an authored namesake as the library.
use yog_script_analyze::{CollectionKind, Type, check};

#[test]
fn library_collection_identity_is_lost_on_shadowing() {
    let list_type = Type::Own("List".into(), vec![Type::I32]);
    let view_type = Type::Own("IReadOnlyList".into(), vec![Type::I32]);
    let enumerable = Type::Own("IEnumerable".into(), vec![Type::I32]);
    let read_only_collection = Type::Own("IReadOnlyCollection".into(), vec![Type::I32]);
    let dictionary = Type::Own("Dictionary".into(), vec![Type::I32, Type::I64]);
    let ordinary = check("Plain.ys", "public sealed class Plain {}");
    assert_eq!(
        ordinary.types.collections().checked(&list_type),
        Some((CollectionKind::List, &Type::I32))
    );
    assert_eq!(
        ordinary.types.collections().checked(&view_type),
        Some((CollectionKind::ReadOnlyList, &Type::I32))
    );
    assert_eq!(
        ordinary.types.collections().checked(&enumerable),
        Some((CollectionKind::Enumerable, &Type::I32))
    );
    assert_eq!(
        ordinary.types.collections().checked(&read_only_collection),
        Some((CollectionKind::ReadOnlyCollection, &Type::I32))
    );
    assert_eq!(
        ordinary.types.collections().dictionary(&dictionary),
        Some((&Type::I32, &Type::I64))
    );
    let shadowed = check(
        "Shadow.ys",
        "public sealed class List<T> {} public interface IReadOnlyList<T> {} public interface IEnumerable<T> {} public interface IReadOnlyCollection<T> {} public class Dictionary<K,V> {}",
    );
    assert_eq!(shadowed.types.collections().dictionary(&dictionary), None);
    assert_eq!(shadowed.types.collections().checked(&list_type), None);
    assert_eq!(shadowed.types.collections().checked(&view_type), None);
    assert_eq!(shadowed.types.collections().checked(&enumerable), None);
    assert_eq!(
        shadowed.types.collections().checked(&read_only_collection),
        None
    );
}
