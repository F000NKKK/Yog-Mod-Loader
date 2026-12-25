use super::*;

#[test]
fn a_missing_pipes_mod_is_rejected_before_loading_vlsi() {
    let required = ["yog-pipes".to_owned()];
    let error = resolve([("yog-vlsi", required.as_slice())]).unwrap_err();
    assert_eq!(
        error,
        Error::Missing(vec![("yog-vlsi".into(), "yog-pipes".into())])
    );
    assert!(error.to_string().contains("yog-vlsi requires yog-pipes"));
    assert_eq!(
        resolve([("yog-vlsi", required.as_slice()), ("yog-pipes", &[])]),
        Ok(vec![1, 0])
    );
}

#[test]
fn validates_transitive_requirements_duplicates_and_cycles() {
    let b = ["b".to_owned()];
    let c = ["c".to_owned()];
    let a = ["a".to_owned()];
    assert_eq!(
        resolve([("a", b.as_slice()), ("b", c.as_slice())]),
        Err(Error::Missing(vec![("b".into(), "c".into())]))
    );
    assert_eq!(
        resolve([("a", b.as_slice()), ("b", c.as_slice()), ("c", &[])]),
        Ok(vec![2, 1, 0])
    );
    assert_eq!(
        resolve([("a", &[][..]), ("a", &[][..])]),
        Err(Error::Duplicate("a".into()))
    );
    assert_eq!(
        resolve([("a", b.as_slice()), ("b", a.as_slice())]),
        Err(Error::Cycle)
    );
    assert_eq!(resolve([("a", a.as_slice())]), Err(Error::Cycle));
    assert_eq!(resolve(std::iter::empty()), Ok(vec![]));
}

#[test]
fn actual_archive_manifest_stops_loading_before_registration() {
    use std::{fs, io::Write};
    use yog_formats::manifest::Built;
    let root = std::env::temp_dir().join(format!("yog-required-mods-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let result = {
        let manifest = Built {
            id: "yog-vlsi".into(),
            name: "VLSI".into(),
            version: "0.3.0".into(),
            dependencies: vec!["yog-pipes".into()],
            ..Built::default()
        };
        let mut zip = zip::ZipWriter::new(fs::File::create(root.join("vlsi.yog")).unwrap());
        zip.start_file(
            yog_ids::archive::MANIFEST,
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(&yog_data::to_bytes(&manifest)).unwrap();
        zip.finish().unwrap();
        crate::mods::loading::load_mods(&root, &crate::globals::API_TABLE)
    };
    fs::remove_dir_all(&root).unwrap();
    assert!(result.unwrap_err().contains("yog-vlsi requires yog-pipes"));
}

#[test]
#[ignore = "requires the locally built public SDK VLSI and Pipes packages"]
fn published_sdk_packages_have_the_required_runtime_dependency() {
    use crate::mods::loading::read_mod_info;
    let vlsi = read_mod_info(std::path::Path::new(
        &std::env::var("YOG_VLSI_FIXTURE").unwrap(),
    ));
    let pipes = read_mod_info(std::path::Path::new(
        &std::env::var("YOG_PIPES_FIXTURE").unwrap(),
    ));
    assert_eq!(vlsi.id, "yog-vlsi");
    assert_eq!(pipes.id, "yog-pipes");
    assert_eq!(
        resolve([(vlsi.id.as_str(), vlsi.dependencies.as_slice())]),
        Err(Error::Missing(vec![(
            "yog-vlsi".into(),
            "yog-pipes".into()
        )]))
    );
    assert_eq!(
        resolve([
            (vlsi.id.as_str(), vlsi.dependencies.as_slice()),
            (pipes.id.as_str(), pipes.dependencies.as_slice())
        ]),
        Ok(vec![1, 0])
    );
}
