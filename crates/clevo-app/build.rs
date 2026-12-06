use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

fn render_blue_c_bgra(size: usize) -> Vec<u8> {
    let mut bgra = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let outer_r = size as f32 * 0.455;
    let ring_in = size as f32 * 0.225;
    let ring_out = size as f32 * 0.320;
    let gap_x = size as f32 * 0.06;
    let gap_y = size as f32 * 0.14;

    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= outer_r + 0.8 {
                let edge_alpha = ((outer_r + 0.5 - dist).clamp(0.0, 1.0) * 255.0) as u8;
                let on_ring = (ring_in..=ring_out).contains(&dist)
                    && !(dx > gap_x && dy.abs() < gap_y);
                if on_ring {
                    bgra[idx] = 255;
                    bgra[idx + 1] = 255;
                    bgra[idx + 2] = 255;
                    bgra[idx + 3] = edge_alpha;
                } else {
                    // Clevo blue (#1C64E1) in BGRA
                    bgra[idx] = 225;
                    bgra[idx + 1] = 100;
                    bgra[idx + 2] = 28;
                    bgra[idx + 3] = edge_alpha;
                }
            }
        }
    }
    bgra
}

fn build_multi_ico(sizes: &[usize]) -> Vec<u8> {
    let mut images = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let bgra = render_blue_c_bgra(sz);
        let and_row_bytes = sz.div_ceil(32) * 4;
        let and_size = and_row_bytes * sz;
        let mut bmp = Vec::with_capacity(40 + bgra.len() + and_size);
        // BITMAPINFOHEADER (40 bytes)
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(sz as i32).to_le_bytes());
        bmp.extend_from_slice(&((sz as i32) * 2).to_le_bytes()); // height * 2 for XOR+AND
        bmp.extend_from_slice(&1u16.to_le_bytes()); // planes
        bmp.extend_from_slice(&32u16.to_le_bytes()); // 32 bpp
        bmp.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        bmp.extend_from_slice(&((bgra.len() + and_size) as u32).to_le_bytes());
        bmp.extend_from_slice(&[0u8; 16]);
        // BMP rows are bottom-up
        for y in (0..sz).rev() {
            let start = y * sz * 4;
            bmp.extend_from_slice(&bgra[start..start + sz * 4]);
        }
        bmp.resize(bmp.len() + and_size, 0);
        images.push((sz, bmp));
    }

    let count = images.len() as u16;
    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = ICO
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6 + images.len() * 16;
    for (sz, bmp) in &images {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim);
        ico.push(dim);
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(bmp.len() as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += bmp.len();
    }
    for (_, bmp) in images {
        ico.extend_from_slice(&bmp);
    }
    ico
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let manifest = Path::new(&manifest_dir).join("app.manifest");
    if manifest.exists() {
        println!("cargo:rerun-if-changed={}", manifest.display());
    }

    let out_dir = env::var("OUT_DIR").unwrap();
    let ico_path = Path::new(&out_dir).join("blue_c.ico");
    let ico_bytes = build_multi_ico(&[16, 32, 48, 64]);
    let has_ico = fs::write(&ico_path, ico_bytes).is_ok();

    let profile = env::var("PROFILE").unwrap_or_default();
    let embed_manifest = manifest.exists() && profile == "release";

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "msvc" {
        if embed_manifest {
            println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
            // 关掉链接器自动生成的 UAC 片段：app.manifest 已声明 requireAdministrator，
            // 若链接器再合并一份 level="asInvoker" 的片段，mt.exe 会因 level 冲突报 LNK1327。
            println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
            println!(
                "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
                manifest.display()
            );
        }
    } else if target_env == "gnu" {
        let rc_path = Path::new(&out_dir).join("app_resources.rc");
        let obj_path = Path::new(&out_dir).join("app_resources.o");

        let mut rc_content = String::new();
        if has_ico {
            let p = ico_path.display().to_string().replace('\\', "/");
            rc_content.push_str(&format!("1 ICON \"{p}\"\n"));
        }
        if embed_manifest {
            let p = manifest.display().to_string().replace('\\', "/");
            rc_content.push_str(&format!("1 24 \"{p}\"\n"));
        }

        if !rc_content.is_empty() && fs::write(&rc_path, rc_content).is_ok() {
            let windres = env::var("WINDRES").unwrap_or_else(|_| "windres".to_string());
            let status = Command::new(windres)
                .args([
                    rc_path.to_str().unwrap(),
                    "-O",
                    "coff",
                    "-o",
                    obj_path.to_str().unwrap(),
                ])
                .status();
            if status.is_ok_and(|s| s.success()) {
                println!("cargo:rustc-link-arg-bins={}", obj_path.display());
            } else {
                println!("cargo:warning=windres failed to compile Windows manifest/icon resource");
            }
        }
    }
}
