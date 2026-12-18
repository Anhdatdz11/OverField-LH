#![forbid(unsafe_code)]

use serde::Deserialize;
use std::{collections::BTreeMap, env, error::Error, fs, path::PathBuf};

#[derive(Deserialize)]
struct Registry {
    total_commands: usize,
    commands: Vec<Command>,
}

#[derive(Deserialize)]
struct Command {
    message_name: String,
    msg_id: u32,
}

fn main() -> Result<(), Box<dyn Error>> {
    let proto = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../proto");
    let include = protoc_bin_vendored::include_path()?;
    let sources = ["enum.proto", "common.proto", "player.proto"].map(|file| proto.join(file));
    for path in &sources {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let registry_path = proto.join("command_registry.json");
    println!("cargo:rerun-if-changed={}", registry_path.display());

    let registry: Registry = serde_json::from_slice(&fs::read(registry_path)?)?;
    let text = fs::read_to_string(&sources[2])?;
    let mut msg = None;
    let mut source_ids = BTreeMap::new();
    for line in text.lines() {
        if let Some(declaration) = line.strip_prefix("message ") {
            msg = declaration.split_whitespace().next();
        }
        if let Some(id) = line.trim().strip_prefix("option (pb.msg_id) = ") {
            let name = msg.ok_or("command without top-level message")?;
            let id: u32 = id.trim_end_matches(';').parse()?;
            assert!(source_ids.insert(id, name).is_none(), "duplicate ID {id}");
        }
    }
    assert_eq!(registry.total_commands, registry.commands.len());
    assert_eq!(registry.total_commands, source_ids.len());

    let mut output = String::from("pub mod commands {\n    use lh_types::MsgId;\n");
    for Command {
        message_name,
        msg_id,
    } in registry.commands
    {
        assert_eq!(
            source_ids.remove(&msg_id),
            Some(message_name.as_str()),
            "registry ID {msg_id}"
        );
        use std::fmt::Write;
        let name = constant_name(&message_name);
        writeln!(output, "    pub const {name}: MsgId = MsgId({msg_id});")?;
    }
    output.push_str("}\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("commands.rs"), output)?;
    prost_build::Config::new()
        .file_descriptor_set_path(out.join("boot-schema.bin"))
        .protoc_executable(protoc_bin_vendored::protoc_bin_path()?)
        .protoc_arg("--fatal_warnings")
        .btree_map(["."])
        .compile_protos(&sources, &[proto, include])?;
    Ok(())
}

fn constant_name(name: &str) -> String {
    let mut result = String::new();
    let mut previous = None::<char>;
    let mut chars = name.chars().peekable();
    while let Some(current) = chars.next() {
        if current.is_ascii_uppercase()
            && previous.is_some_and(|ch| {
                ch.is_ascii_lowercase()
                    || ch.is_ascii_digit()
                    || (ch.is_ascii_uppercase()
                        && chars.peek().is_some_and(char::is_ascii_lowercase))
            })
        {
            result.push('_');
        }
        result.push(current.to_ascii_uppercase());
        previous = Some(current);
    }
    result
}
