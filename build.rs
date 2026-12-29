use std::{env, fs, path::PathBuf, process::Command};

use windows::{
    Win32::Graphics::Direct3D::Fxc::*,
    core::{PCSTR, Result, s},
};

// Compile the three fixed programs once per build. Startup and monitor
// changes must never run the HLSL compiler on the wallpaper worker.
fn bytecode(entry: PCSTR, profile: PCSTR) -> Result<Vec<u8>> {
    let source = include_bytes!("src/scenery.hlsl");
    let (mut shader, mut report) = (None, None);
    unsafe {
        let result = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("scenery.hlsl"),
            None,
            None,
            entry,
            profile,
            D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut shader,
            Some(&mut report),
        );
        if let Some(blob) = report {
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            eprintln!("{}", String::from_utf8_lossy(bytes));
        }
        result?;
        let blob = shader.expect("D3DCompile succeeded without bytecode");
        let bytes =
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        Ok(bytes.to_vec())
    }
}

fn entry(output: &mut Vec<u8>, kind: u16, id: u16, bytes: &[u8]) {
    output.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    output.extend_from_slice(&32u32.to_le_bytes());
    for x in [65535u16, kind, 65535, id, 0, 0, 0x1030, 0, 0, 0, 0, 0] {
        output.extend_from_slice(&x.to_le_bytes());
    }
    output.extend_from_slice(bytes);
    while !output.len().is_multiple_of(4) {
        output.push(0)
    }
}
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=Lunokray.ico");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=src/scenery.hlsl");
    for (name, entry_point, profile) in [
        ("vertex", s!("vertex"), s!("vs_4_0")),
        ("pixel", s!("pixel"), s!("ps_4_0")),
        ("snow_pixel", s!("snow_pixel"), s!("ps_4_0")),
    ] {
        let code = bytecode(entry_point, profile)
            .unwrap_or_else(|e| panic!("scenery.hlsl {name} failed: {e}"));
        assert!(code.starts_with(b"DXBC"), "invalid bytecode for {name}");
        fs::write(dir.join(format!("{name}.cso")), code).unwrap();
    }
    let icon = fs::read("Lunokray.ico").unwrap();
    let mut result = Vec::new();
    entry(&mut result, 0, 0, &[]);
    result[20] = 0;
    result[21] = 0;
    entry(&mut result, 24, 1, &fs::read("app.manifest").unwrap());
    let mut group = icon[0..6].to_vec();
    for i in 0..u16::from_le_bytes(icon[4..6].try_into().unwrap()) {
        let n = 6 + i as usize * 16;
        let size = u32::from_le_bytes(icon[n + 8..n + 12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(icon[n + 12..n + 16].try_into().unwrap()) as usize;
        entry(&mut result, 3, i + 1, &icon[start..start + size]);
        group.extend_from_slice(&icon[n..n + 12]);
        group.extend_from_slice(&(i + 1).to_le_bytes());
    }
    entry(&mut result, 14, 1, &group);
    let src = dir.join("lunokray.res");
    let dst = dir.join("lunokray.o");
    fs::write(&src, result).unwrap();
    let ok = Command::new("windres.exe")
        .args(["-J", "res", "-O", "coff", "-i"])
        .arg(&src)
        .arg("-o")
        .arg(&dst)
        .status()
        .unwrap();
    assert!(ok.success());
    println!("cargo:rustc-link-arg={}", dst.display());
}
