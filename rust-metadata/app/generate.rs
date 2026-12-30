// ------------------------------------------------------------
// Copyright (c) Microsoft Corporation.  All rights reserved.
// Licensed under the MIT License (MIT). See License.txt in the repo root for license information.
// ------------------------------------------------------------

use std::path::{Path, PathBuf};
use std::process::Command;

use windows_clang::{Input, Target, ValueKind, capture_partial, projection};
use windows_clang_metadata::reader::{File, Index};

// MIDL-generated header stems, in dependency order.
const PARTITIONS: &[&str] = &[
    "FabricTypes",
    "FabricCommon",
    "FabricClient",
    "FabricRuntime",
    "FabricTransport",
];

const IDLS: &[(&str, &str)] = &[
    (r"idl\FabricTypes.idl", "FabricTypes"),
    (r"idl\FabricCommon.idl", "FabricCommon"),
    (r"idl\FabricClient.idl", "FabricClient"),
    (r"idl\FabricRuntime.idl", "FabricRuntime"),
    (r"internal_idl\fabrictransport_.idl", "FabricTransport"),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crate has a parent directory");
    let out = repo.join("target").join("metadata-gen");
    let headers = out.join("headers");
    let winmd_dir = out.join("winmd");
    let winmd_out = repo
        .join("mssf-metadata")
        .join("Windows.ServiceFabric.winmd");
    recreate_dir(&headers)?;
    recreate_dir(&winmd_dir)?;
    std::fs::create_dir_all(winmd_out.parent().unwrap())?;

    let include = std::env::var("INCLUDE")
        .expect("INCLUDE not set - run inside a VS Developer PowerShell (see run.ps1)");
    let mut arguments = vec![format!("-I{}", headers.display())];
    for dir in include.split(';').filter(|dir| !dir.is_empty()) {
        arguments.extend(["-isystem".to_string(), dir.to_string()]);
    }

    // The flat Win32 metadata supplies both native types and RDL's attributes.
    let win32_winmd = out.join("Windows.Win32.winmd");
    std::fs::write(&win32_winmd, windows_default::WIN32)?;

    let midl = find_midl();
    println!("midl: {}", midl.display());
    for (idl, header) in IDLS {
        run_midl(&midl, repo, idl, header, &headers)?;
    }

    let mut reference_paths = vec![win32_winmd.clone()];
    let mut rdl_inputs = Vec::new();
    let agile_seed = repo
        .join("rust-metadata")
        .join("seed")
        .join("FabricAgile.rdl");

    for header in PARTITIONS {
        println!("scraping {header}");
        let reference_files = reference_paths
            .iter()
            .map(|path| {
                File::read(path)
                    .ok_or_else(|| format!("invalid metadata reference {}", path.display()))
            })
            .collect::<Result<_, _>>()?;
        let reference_index = Index::new(reference_files);
        let references = projection::References::new(&reference_index);
        let input = Input {
            name: format!("{header}.cpp"),
            source: format!("#include \"{header}.h\"\n"),
            arguments: arguments.clone(),
            root_paths: Some(vec![headers.join(format!("{header}.h"))]),
            external_interfaces: references.native_interfaces()?,
            ..Default::default()
        };
        let captured = capture_partial(&[input], &[Target::X86, Target::X64, Target::Arm64])?;
        let imports = captured
            .snapshots
            .iter()
            .flat_map(|snapshot| &snapshot.values)
            .filter(|value| {
                value
                    .observations
                    .iter()
                    .any(|observation| matches!(observation.kind, ValueKind::Function { .. }))
            })
            .map(|value| {
                (
                    value.name.clone(),
                    projection::Import {
                        library: format!("{header}.dll"),
                        name: None,
                    },
                )
            })
            .collect::<projection::Imports>();
        let projected = projection::project_partial_with_options(
            captured,
            &format!("Windows.ServiceFabric.{header}"),
            &projection::Options {
                references: Some(&references),
                imports: Some(&imports),
            },
        )?;
        for omission in &projected.omissions {
            eprintln!("{header}: {omission}");
        }
        let rdls = projected
            .output
            .partitions
            .into_values()
            .map(|partition| partition.rdl)
            .collect::<Vec<_>>();
        assert!(!rdls.is_empty(), "no RDL emitted for {header}");

        // Later captures resolve dependencies against the original native contracts.
        let part_winmd = winmd_dir.join(format!("{header}.winmd"));
        windows_rdl::reader()
            .input_texts(&rdls)
            .references(&reference_paths)
            .output(&part_winmd)
            .write()?;
        reference_paths.push(part_winmd);

        // Apply Service Fabric compatibility attributes only to the final inputs.
        rdl_inputs.extend(rdls.iter().map(|text| preserve_projection_contracts(text)));
    }

    println!(
        "compiling {} RDL inputs plus agility seed",
        rdl_inputs.len()
    );
    windows_rdl::reader()
        .input_texts(&rdl_inputs)
        .input(&agile_seed)
        .reference(&win32_winmd)
        .output(&winmd_out)
        .write()?;

    windows_rdl::writer()
        .input(&winmd_out)
        .output(out.join("Windows.ServiceFabric.final.rdl"))
        .write()?;
    println!("wrote {}", winmd_out.display());
    Ok(())
}

fn recreate_dir(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        std::fs::remove_dir_all(path)?;
    }
    std::fs::create_dir_all(path)
}

fn preserve_projection_contracts(input: &str) -> String {
    let text = input
        .replace("::Win32::LPCWSTR", "::Win32::PCWSTR")
        .replace("#[repr(i32)]", "#[repr(i32)] #[scoped]");
    add_agility_attributes(&text)
}

fn add_agility_attributes(input: &str) -> String {
    const ATTRIBUTE: &str = "#[Windows::ServiceFabric::Metadata::MarshalingBehavior(Agile)]";

    let mut output = String::with_capacity(input.len());
    for line in input.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        let trimmed = content.trim_start();
        if let Some(declaration) = trimmed.strip_prefix("interface ") {
            let name = declaration
                .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
                .next()
                .unwrap_or_default();
            if name.len() > "IFabric".len()
                && name.starts_with("IFabric")
                && name
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '_')
            {
                let indent = &content[..content.len() - trimmed.len()];
                output.push_str(indent);
                output.push_str(ATTRIBUTE);
                output.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
            }
        }
        output.push_str(line);
    }
    output
}

/// Locates the newest `x64\midl.exe` under the Windows Kits 10 bin directory.
fn find_midl() -> PathBuf {
    if let Some(path) = std::env::var_os("SF_METADATA_MIDL") {
        let path = PathBuf::from(path);
        assert!(
            path.is_file(),
            "SF_METADATA_MIDL does not point to a file: {}",
            path.display()
        );
        return path;
    }

    let base = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(base)
        .expect("Windows Kits 10 bin directory")
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("x64").join("midl.exe"))
        .filter(|p| p.is_file())
        .collect();
    candidates.sort();
    candidates
        .pop()
        .expect("no x64\\midl.exe found under Windows Kits 10 bin")
}

fn run_midl(
    midl: &Path,
    repo: &Path,
    idl: &str,
    header: &str,
    headers: &Path,
) -> std::io::Result<()> {
    let status = Command::new(midl)
        .current_dir(repo)
        .args(["/nologo", "/char", "signed", "/env", "x64", "/notlb"])
        .arg("/I")
        .arg(repo.join("idl"))
        .arg("/I")
        .arg(repo.join("internal_idl"))
        .arg("/out")
        .arg(headers)
        .arg("/h")
        .arg(format!("{header}.h"))
        .arg(repo.join(idl))
        .status()?;
    assert!(status.success(), "midl failed for {idl}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{add_agility_attributes, preserve_projection_contracts};

    #[test]
    fn preserves_string_aliases_and_enum_wrappers() {
        let output = preserve_projection_contracts(concat!(
            "type FABRIC_URI = super::super::Win32::LPCWSTR;\n",
            "#[repr(i32)]\nenum FABRIC_HEALTH_STATE { INVALID = 0 }\n",
        ));
        assert!(output.contains("type FABRIC_URI = super::super::Win32::PCWSTR;"));
        assert!(output.contains("#[repr(i32)] #[scoped]\nenum FABRIC_HEALTH_STATE"));
    }

    #[test]
    fn marks_only_ifabric_interfaces_as_agile() {
        let input = concat!(
            "            interface IFabricClient : IUnknown {\n",
            "            interface IExtentLogicalLog : IUnknown {\n",
            "            interface IFabric : IUnknown {\n",
            "            interface IFabric_Test : IUnknown {\n",
        );

        let output = add_agility_attributes(input);

        assert_eq!(output.matches("MarshalingBehavior(Agile)").count(), 2);
        assert!(output.contains("MarshalingBehavior(Agile)]\n            interface IFabricClient"));
        assert!(output.contains("MarshalingBehavior(Agile)]\n            interface IFabric_Test"));
        assert!(
            !output.contains("MarshalingBehavior(Agile)]\n            interface IExtentLogicalLog")
        );
        assert!(!output.contains("MarshalingBehavior(Agile)]\n            interface IFabric :"));
    }
}
