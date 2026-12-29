//! The service as a tool calls it: requests of plain values, plain answers.

use yog_data::Value;

use super::{Request, ServiceError, answer};

/// `method` called with `params` (Yog Data text).
fn call(method: &str, params: &str) -> Result<Value, ServiceError> {
    answer(&Request {
        method: method.into(),
        params: yog_data::text::parse_value(params).unwrap(),
    })
}

fn at<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, k| match k.parse::<usize>() {
        Ok(i) => &v.as_list().unwrap()[i],
        Err(_) => v.get(k).unwrap(),
    })
}

#[test]
fn yres_round_trips_through_the_service() {
    let text = r##"{ "title": "Hi", "n": 3, "logo": "@bytes:iVBORw0KGgo=", "c": { "type": "color", "value": "#FF0000", "comment": "red" } }"##;
    let parsed = answer(&Request {
        method: "yres.parse".into(),
        params: Value::Map([("text", Value::from(text))].into_iter().collect()),
    })
    .unwrap();
    assert_eq!(
        at(&parsed, &["entries", "2", "type"]).as_str(),
        Some("image")
    );
    assert_eq!(
        at(&parsed, &["entries", "2", "value"]).as_str(),
        Some("@bytes:iVBORw0KGgo=")
    );
    let named = call(
        "yres.parse",
        r#"{ text: "{ \"cad.0_x\": \"a\", \"1a\": \"b\" }", set: "Items", mod: "m" }"#,
    )
    .unwrap();
    assert_eq!(
        at(&named, &["entries", "0", "accessor"]).as_str(),
        Some("cad_0_x")
    );
    assert!(at(&named, &["entries", "0"]).get("nameProblem").is_none());
    assert!(
        at(&named, &["entries", "1", "nameProblem"])
            .as_str()
            .is_some()
    );
    assert_eq!(
        at(&named, &["entries", "0", "translationKey"]).as_str(),
        Some("item.m.cad.0_x")
    );
    let entries = at(&parsed, &["entries"]).clone();
    let written = answer(&Request {
        method: "yres.write".into(),
        params: Value::Map([("entries", entries)].into_iter().collect()),
    })
    .unwrap();
    let again = answer(&Request {
        method: "yres.parse".into(),
        params: Value::Map([("text", written)].into_iter().collect()),
    })
    .unwrap();
    assert_eq!(
        at(&again, &["entries", "3", "comment"]).as_str(),
        Some("red")
    );
    assert!(call("nope", "null").is_err());
}

#[test]
fn typed_values_are_classified_by_the_service() {
    let r = call(
        "typed.classify",
        r#"{ values: ["@item:stick", "@tag:item:c:dusts", "@res:Strings.a.b", "@@x", "plain", "@Item:x"] }"#,
    )
    .unwrap();
    let t = |i: &str| at(&r, &[i, "t"]).as_str();
    assert_eq!(t("0"), Some("ref"));
    assert_eq!(at(&r, &["0", "id"]).as_str(), Some("minecraft:stick"));
    assert_eq!(t("1"), Some("tag"));
    assert_eq!(t("2"), Some("res"));
    // A string in the model is as spelled: the text `@x` is `@@x`.
    let text = yog_data::read_value::<String>(at(&r, &["3", "v"])).ok();
    assert_eq!(text.as_deref(), Some("@x"));
    assert_eq!(at(&r, &["4", "v"]).as_str(), Some("plain"));
    assert!(at(&r, &["5", "error"]).as_str().is_some());
}

#[test]
fn data_is_read_patched_and_formatted_through_the_service() {
    let text = "{\n  // c\n  a: 1,\n  b: \"@item:x\"\n}";
    let parse = |t: &str| {
        answer(&Request {
            method: "data.parse".into(),
            params: Value::Map([("text", Value::from(t))].into_iter().collect()),
        })
    };
    let value = parse(text).unwrap();
    assert_eq!(value.get("b").and_then(Value::as_str), Some("@item:x"));
    let mut next = value.clone();
    if let Value::Map(m) = &mut next {
        m.insert("a", Value::Int(2));
    }
    let patched = answer(&Request {
        method: "data.patch".into(),
        params: Value::Map(
            [("text", Value::from(text)), ("next", next)]
                .into_iter()
                .collect(),
        ),
    })
    .unwrap();
    assert_eq!(
        patched.as_str(),
        Some(text.replace("a: 1", "a: 2").as_str())
    );
    assert_eq!(parse("{ a: }").unwrap_err().problems[0].line, Some(1));
    assert_eq!(
        call("data.format", "{ value: [1, 2] }").unwrap().as_str(),
        Some("[1, 2]")
    );
}

#[test]
fn a_request_is_named_as_the_tools_write_it() {
    use yog_ids::serve_request as R;
    assert_eq!(
        yog_data::schema::field_names(&<Request as yog_data::Schema>::shape()),
        [R::METHOD, R::PARAMS]
    );
}

#[test]
fn a_source_is_saved_binary_and_read_as_text() {
    let dir = std::env::temp_dir().join(format!("yog-serve-source-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ruby.yblock");
    let path = Value::from(file.to_string_lossy().as_ref());
    let save = |text: &str| {
        answer(&Request {
            method: "source.write".into(),
            params: Value::Map(
                [("path", path.clone()), ("text", Value::from(text))]
                    .into_iter()
                    .collect(),
            ),
        })
    };
    save("{\n  // Hard.\n  hardness: 3\n}").unwrap();
    assert!(yog_data::source::is_binary(&std::fs::read(&file).unwrap()));
    let read = answer(&Request {
        method: "source.read".into(),
        params: Value::Map([("path", path.clone())].into_iter().collect()),
    })
    .unwrap();
    let text = read.as_str().unwrap();
    let back = yog_data::text::parse_value(text).unwrap();
    assert_eq!(back.get("$hardness").and_then(Value::as_str), Some("Hard."));
    assert_eq!(back.get("hardness"), Some(&Value::Int(3)));
    assert_eq!(save("{ a: }").unwrap_err().problems[0].line, Some(1));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_parameter_that_doesnt_read_says_where() {
    let e = call(
        "content_texture",
        r#"{ path: "/nowhere/a.yblock", texture: "@item:stick" }"#,
    )
    .unwrap_err();
    assert_eq!(e.problems.len(), 1);
    assert_eq!(e.problems[0].path.to_string(), "texture");
    assert!(e.message.contains("texture"), "{e:?}");
}

/// What the editors ask with their files' values as written.
#[test]
fn textures_and_advancements_take_references_as_written() {
    use base64::Engine as _;
    let dir = std::env::temp_dir().join(format!("yog-serve-refs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("content")).unwrap();
    std::fs::write(dir.join("yog.toml"), "[mod]\nid = \"mymod\"\n").unwrap();
    let file = dir.join("content/ruby.yblock");
    std::fs::write(&file, "{}").unwrap();
    let png = yog_media::image::encode_png(&yog_media::image::Image {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 255],
    })
    .unwrap();
    let p = file.to_string_lossy();
    let png = base64::engine::general_purpose::STANDARD.encode(&png);
    call(
        "content_save_texture",
        &format!(r#"{{ path: "{p}", texture: "@texture:mymod:block/ruby", png: "{png}" }}"#),
    )
    .unwrap();
    let texture = |t: &str| {
        call(
            "content_texture",
            &format!(r#"{{ path: "{p}", texture: "{t}" }}"#),
        )
    };
    assert!(texture("@texture:mymod:block/ruby").is_ok());

    // The texture editor feeds the ID returned by texture_file_id back to
    // content_texture. A String result is escaped as @@texture by Schema;
    // a typed ID flattens to exactly one @ and survives the binary transport.
    let texture_path = dir.join("resources/block/ruby.ytexture");
    let path = Value::from(texture_path.to_string_lossy().as_ref());
    let roundtrip = |method: &str, params: Vec<(&str, Value)>| {
        let request = Request {
            method: method.into(),
            params: Value::Map(params.into_iter().collect()),
        };
        let request = yog_data::read_bytes::<Request>(&yog_data::to_bytes(&request)).unwrap();
        let reply = answer(&request).unwrap();
        yog_data::read_bytes::<Value>(&yog_data::to_bytes(&reply)).unwrap()
    };
    let id = roundtrip("texture_file_id", vec![("path", path.clone())]);
    assert_eq!(id.as_str(), Some("@texture:mymod:block/ruby"));
    let loaded = roundtrip(
        "content_texture",
        vec![("path", path.clone()), ("texture", id.clone())],
    );
    assert_eq!(
        loaded.get("url").and_then(Value::as_str),
        Some(format!("data:image/png;base64,{png}").as_str())
    );
    assert_eq!(loaded.get("writable"), Some(&Value::Bool(true)));
    // The picker is the other producer of these same texture references.
    let choices = roundtrip("content_textures", vec![("path", path.clone())]);
    let choice = choices
        .as_list()
        .unwrap()
        .iter()
        .find_map(|choice| {
            let value = choice.get("value")?;
            (value.as_str() == id.as_str()).then_some(value.clone())
        })
        .expect("the picker returns the texture's unescaped ID");
    assert_eq!(
        roundtrip("body_texture", vec![("path", path), ("texture", choice)]).get("url"),
        loaded.get("url")
    );
    // A bare id isn't a reference: said, at the parameter.
    let bare = texture("mymod:block/ruby").unwrap_err();
    assert_eq!(bare.problems[0].path.to_string(), "texture");
    assert_eq!(
        bare.problems[0].code.map(yog_data::Code::as_str),
        Some(yog_data::Problem::NotAReference.code())
    );
    let missing = texture("@texture:mymod:block/none").unwrap_err();
    assert_eq!(
        missing.problems[0].code.map(yog_data::Code::as_str),
        Some(yog_ids::request_problem::NOT_FOUND)
    );
    let args = format!(
        r#"{{ args: {{ path: "{p}", selected: "mymod:next", nodes: [
            {{ id: "mymod:root", parent: null, icon: "@item:minecraft:stick", frame: "task", title: "Root", description: "@lang:gui.done", background: "minecraft:textures/block/calcite.png" }},
            {{ id: "mymod:next", parent: "@advancement:mymod:root", icon: "@block:minecraft:stone", frame: null, title: null, description: null, background: null }}
        ], hover: null }} }}"#
    );
    let drawn = call("advancement_render", &args);
    assert!(drawn.is_ok(), "{drawn:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Reproduce the texture editor's two binary requests on an actual mod checkout.
#[test]
#[ignore = "requires a mod project supplied in YOG_TEST_TEXTURE_PROJECT"]
fn project_textures_open_through_binary_service() {
    fn collect(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, files);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("ytexture") {
                files.push(path);
            }
        }
    }
    let project = std::path::PathBuf::from(
        std::env::var_os("YOG_TEST_TEXTURE_PROJECT").expect("texture project required"),
    );
    let mut files = Vec::new();
    collect(&project.join("resources"), &mut files);
    files.sort();
    assert!(!files.is_empty(), "the project has no texture files");
    let roundtrip = |method: &str, params: Vec<(&str, Value)>| {
        let request = Request {
            method: method.into(),
            params: Value::Map(params.into_iter().collect()),
        };
        let request = yog_data::read_bytes::<Request>(&yog_data::to_bytes(&request)).unwrap();
        let reply = answer(&request).unwrap_or_else(|error| panic!("{method}: {error:?}"));
        yog_data::read_bytes::<Value>(&yog_data::to_bytes(&reply)).unwrap()
    };
    for file in &files {
        let original = std::fs::read(file).unwrap();
        let path = Value::from(file.to_string_lossy().as_ref());
        let id = roundtrip("texture_file_id", vec![("path", path.clone())]);
        assert!(
            id.as_str().is_some_and(|id| id.starts_with("@texture:")),
            "{}: {id:?}",
            file.display()
        );
        // The TS client represents a reference as its spelled string and
        // rewrites that string into a binary Value::Str, not a Value::Ref.
        let spelled = Value::from(id.as_str().unwrap());
        let loaded = roundtrip(
            "content_texture",
            vec![("path", path.clone()), ("texture", spelled)],
        );
        let typed = roundtrip("content_texture", vec![("path", path), ("texture", id)]);
        assert_eq!(loaded.get("url"), typed.get("url"));
        let url = loaded.get("url").and_then(Value::as_str).unwrap();
        let png = url.strip_prefix("data:image/png;base64,").unwrap();
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(png)
            .unwrap();
        assert!(
            bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "{}",
            file.display()
        );
        assert_eq!(std::fs::read(file).unwrap(), original);
    }
    println!(
        "Opened {} project textures through binary service",
        files.len()
    );
}

#[test]
fn a_source_being_edited_is_checked_where_it_goes_wrong() {
    let check = |text: &str| {
        call(
            "source.check",
            &format!(
                "{{ path: \"/m/content/ruby.yblock\", text: {} }}",
                yog_data::text::to_string(&Value::from(text))
            ),
        )
        .unwrap()
    };
    let problems = |v: &Value| at(v, &["problems"]).as_list().unwrap().to_vec();
    let clean = problems(&check(
        "{\n  // Hard.\n  model: { parent: \"cube_all\", textures: { all: \"@texture:m:block/ruby\" } },\n  block: { hardness: 3 }\n}",
    ));
    assert!(clean.is_empty(), "{clean:?}");
    let unknown = problems(&check(
        "{\n  model: { parent: \"cube_all\", textures: { all: \"@texture:m:block/ruby\" } },\n  shiny: true\n}",
    ));
    assert_eq!(unknown.len(), 1, "{unknown:?}");
    assert_eq!(
        unknown[0].get("code").and_then(Value::as_str),
        Some(yog_data::Problem::UnknownField.code())
    );
    assert_eq!(unknown[0].get("line"), Some(&Value::Int(3)));
    assert_eq!(unknown[0].get("col"), Some(&Value::Int(3)));
    let syntax = problems(&check("{ hardness: }"));
    assert_eq!(
        syntax[0].get("code").and_then(Value::as_str),
        Some(yog_data::Problem::Syntax.code())
    );
}

#[test]
fn source_completion_resolves_the_unsaved_receiver_from_a_sibling() {
    use yog_ids::{serve_method::SOURCE_COMPLETE, serve_param as P};
    let root = std::env::temp_dir().join(format!("yog-serve-member-{}", std::process::id()));
    let sources = root.join("src");
    std::fs::create_dir_all(&sources).unwrap();
    std::fs::write(root.join("yog.toml"), "").unwrap();
    std::fs::write(
        sources.join("Reader.ys"),
        "public class Reader { public static i32 ReadDefault() => 0; public i32 ReadNext() => 1; }",
    )
    .unwrap();
    let path = sources.join("Usage.ys");
    std::fs::write(&path, "i32 Use() => 0;").unwrap();
    let complete = |prefix: &str| {
        let text = format!("i32 Use(Reader reader) {{ return {prefix}Typo(); }}");
        let offset = text.find("Typo").unwrap();
        answer(&Request {
            method: SOURCE_COMPLETE.into(),
            params: Value::Map(
                [
                    (P::PATH, Value::from(path.to_string_lossy().as_ref())),
                    (P::TEXT, Value::from(text)),
                    (P::OFFSET, Value::Int(i64::try_from(offset).unwrap())),
                ]
                .into_iter()
                .collect(),
            ),
        })
        .unwrap()
    };
    let static_reply = complete("Reader.Re");
    let instance_reply = complete("reader.Re");
    std::fs::remove_dir_all(&root).unwrap();
    for (reply, want) in [(static_reply, "ReadDefault"), (instance_reply, "ReadNext")] {
        assert_eq!(at(&reply, &["names"]).as_list().unwrap().len(), 1);
        assert_eq!(at(&reply, &["names", "0", "spelling"]).as_str(), Some(want));
        assert_eq!(at(&reply, &["names", "0", "kind"]).as_str(), Some("method"));
    }
}
