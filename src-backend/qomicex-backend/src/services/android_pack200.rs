// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android JRE 8 的 `.pack` 解包。
//!
//! Qomicex.Libraries 分发的 JRE 8 归档只带 `lib/rt.jar.pack` 等 Pack200 压缩包，
//! 没有 `rt.jar`；JVM 缺 bootclasspath 会直接报 `java/lang/Object` 找不到。
//! Android 不允许执行应用数据目录里的二进制，改为 `dlopen` JRE 自带的
//! `bin/unpack200`（实际是 SONAME 为 `libunpack.so` 的共享对象）并调用其 `main`。

use std::path::{Path, PathBuf};

const PACK_EXT: &str = "pack";

fn collect_pack_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_pack_files(&path, depth + 1, out);
        } else if file_type.is_file()
            && path.extension().and_then(|ext| ext.to_str()) == Some(PACK_EXT)
        {
            out.push(path);
        }
    }
}

fn pack_target(pack: &Path) -> PathBuf {
    pack.with_extension("")
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn unpack_temp_path(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unpack".to_string());
    target.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()))
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn is_valid_jar(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    zip::ZipArchive::new(file)
        .map(|archive| archive.len() > 0)
        .unwrap_or(false)
}

/// 在 ELF 的 `.symtab` 中查找符号值（相对加载基址的虚拟地址）。
pub(crate) fn find_symbol_value(elf: &[u8], name: &str) -> Option<u64> {
    if elf.len() < 52 || &elf[..4] != b"\x7fELF" {
        return None;
    }
    let class = elf[4];
    if elf[5] != 1 {
        return None;
    }
    let read_u16 = |offset: usize| -> Option<u16> {
        let bytes = elf.get(offset..offset + 2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes = elf.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    let read_u64 = |offset: usize| -> Option<u64> {
        let bytes = elf.get(offset..offset + 8)?;
        Some(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    };
    let (section_offset, section_size, section_count) = if class == 2 {
        if elf.len() < 64 {
            return None;
        }
        (
            read_u64(40)? as usize,
            read_u16(58)? as usize,
            read_u16(60)? as usize,
        )
    } else if class == 1 {
        (
            read_u32(32)? as usize,
            read_u16(46)? as usize,
            read_u16(48)? as usize,
        )
    } else {
        return None;
    };
    if section_size == 0 {
        return None;
    }
    let section = |index: usize| -> Option<(u32, usize, usize, u32, u64)> {
        let offset = section_offset.checked_add(index.checked_mul(section_size)?)?;
        if class == 2 {
            Some((
                read_u32(offset + 4)?,
                read_u64(offset + 24)? as usize,
                read_u64(offset + 32)? as usize,
                read_u32(offset + 40)?,
                read_u64(offset + 56)?,
            ))
        } else {
            Some((
                read_u32(offset + 4)?,
                read_u32(offset + 16)? as usize,
                read_u32(offset + 20)? as usize,
                read_u32(offset + 24)?,
                read_u32(offset + 36)? as u64,
            ))
        }
    };
    let mut symtab = None;
    for index in 0..section_count {
        let (kind, offset, size, link, entsize) = section(index)?;
        if kind == 2 {
            symtab = Some((offset, size, link as usize, entsize as usize));
            break;
        }
    }
    let (symtab_offset, symtab_size, strtab_index, entsize) = symtab?;
    let (_, strtab_offset, strtab_size, _, _) = section(strtab_index)?;
    let entity_size = match class {
        2 => 24,
        _ => 16,
    };
    let step = if entsize >= entity_size {
        entsize
    } else {
        entity_size
    };
    if step == 0 || strtab_size == 0 {
        return None;
    }
    let strtab = elf.get(strtab_offset..strtab_offset.checked_add(strtab_size)?)?;
    let mut index = 0usize;
    while index.checked_mul(step)? + entity_size <= symtab_size {
        let offset = symtab_offset.checked_add(index.checked_mul(step)?)?;
        let name_offset = read_u32(offset)? as usize;
        let (value, section_index) = if class == 2 {
            (read_u64(offset + 8)?, read_u16(offset + 6)?)
        } else {
            (read_u32(offset + 4)? as u64, read_u16(offset + 14)?)
        };
        index += 1;
        if section_index == 0 || value == 0 || name_offset >= strtab.len() {
            continue;
        }
        let rest = &strtab[name_offset..];
        let end = rest
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(rest.len());
        if &rest[..end] == name.as_bytes() {
            return Some(value);
        }
    }
    None
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::sync::Mutex;

    static UNPACK_LOCK: Mutex<()> = Mutex::new(());
    static FAILED_PACKS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    struct Pack200Main {
        function: extern "C" fn(c_int, *mut *mut c_char) -> c_int,
        _handle: *mut c_void,
    }

    fn last_dl_error() -> String {
        unsafe {
            let raw = libc::dlerror();
            if raw.is_null() {
                "unknown dl error".to_string()
            } else {
                CStr::from_ptr(raw).to_string_lossy().into_owned()
            }
        }
    }

    unsafe extern "C" fn find_base_callback(
        info: *mut libc::dl_phdr_info,
        _size: usize,
        data: *mut c_void,
    ) -> c_int {
        let Some(state) = (unsafe { (data as *mut (String, usize)).as_mut() }) else {
            return 0;
        };
        if state.1 != 0 || info.is_null() {
            return 0;
        }
        let info = unsafe { &*info };
        if info.dlpi_name.is_null() {
            return 0;
        }
        let name = unsafe { CStr::from_ptr(info.dlpi_name) }.to_string_lossy();
        if name == state.0 {
            state.1 = info.dlpi_addr as usize;
            return 1;
        }
        0
    }

    fn publish_unpacked(temp: &Path, target: &Path) -> Result<(), String> {
        if std::fs::rename(temp, target).is_ok() {
            return Ok(());
        }
        let _ = std::fs::remove_file(target);
        std::fs::rename(temp, target)
            .map_err(|error| format!("发布 {} 失败：{error}", target.display()))
    }

    impl Pack200Main {
        fn load(binary: &Path) -> Result<Self, String> {
            let canonical = std::fs::canonicalize(binary).unwrap_or_else(|_| binary.to_path_buf());
            let bytes = std::fs::read(&canonical)
                .map_err(|error| format!("读取 {} 失败：{error}", canonical.display()))?;
            let symbol = find_symbol_value(&bytes, "main")
                .ok_or_else(|| format!("{} 中找不到 main 符号", canonical.display()))?;
            let path_text = canonical.to_string_lossy().into_owned();
            let path = CString::new(path_text.as_bytes())
                .map_err(|error| format!("unpack200 路径非法：{error}"))?;
            let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if handle.is_null() {
                return Err(format!(
                    "dlopen {} 失败：{}",
                    canonical.display(),
                    last_dl_error()
                ));
            }
            let mut state = (path_text, 0usize);
            unsafe {
                libc::dl_iterate_phdr(
                    Some(find_base_callback),
                    &mut state as *mut (String, usize) as *mut c_void,
                );
            }
            if state.1 == 0 {
                return Err(format!("找不到已加载的 {}", canonical.display()));
            }
            let address = state.1.wrapping_add(symbol as usize);
            let function: extern "C" fn(c_int, *mut *mut c_char) -> c_int =
                unsafe { std::mem::transmute(address) };
            Ok(Self {
                function,
                _handle: handle,
            })
        }

        fn unpack(&self, pack: &Path, out: &Path) -> Result<i32, String> {
            let args = [
                CString::new("unpack200").map_err(|error| error.to_string())?,
                CString::new(pack.to_string_lossy().as_bytes())
                    .map_err(|error| error.to_string())?,
                CString::new(out.to_string_lossy().as_bytes())
                    .map_err(|error| error.to_string())?,
            ];
            let mut pointers: Vec<*mut c_char> =
                args.iter().map(|arg| arg.as_ptr() as *mut c_char).collect();
            Ok((self.function)(
                pointers.len() as c_int,
                pointers.as_mut_ptr(),
            ))
        }
    }

    pub(crate) fn unpack_jre_pack200(java_home: &Path) -> Result<(), String> {
        let _guard = UNPACK_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let mut packs = Vec::new();
        collect_pack_files(&java_home.join("lib"), 0, &mut packs);
        if packs.is_empty() {
            return Ok(());
        }
        packs.sort();
        let binary = java_home.join("bin").join("unpack200");
        let mut unpacker: Option<Pack200Main> = None;
        let mut unpacked = 0usize;
        let mut first_error: Option<String> = None;
        for pack in packs {
            let target = pack_target(&pack);
            if is_valid_jar(&target) {
                let _ = std::fs::remove_file(&pack);
                continue;
            }
            let already_failed = {
                let failed = FAILED_PACKS
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner());
                failed.contains(&pack)
            };
            if already_failed {
                first_error.get_or_insert_with(|| format!("{} 此前解包失败", pack.display()));
                continue;
            }
            if unpacker.is_none() {
                match Pack200Main::load(&binary) {
                    Ok(value) => unpacker = Some(value),
                    Err(error) => {
                        tracing::warn!(error = %error, "无法加载 JRE unpack200");
                        return Err(error);
                    }
                }
            }
            let Some(loader) = unpacker.as_ref() else {
                return Err("JRE unpack200 未就绪".to_string());
            };
            let temp = unpack_temp_path(&target);
            let result = match loader.unpack(&pack, &temp) {
                Ok(0) if is_valid_jar(&temp) => publish_unpacked(&temp, &target),
                Ok(code) => Err(format!("unpack200 返回 {code}")),
                Err(error) => Err(error),
            };
            match result {
                Ok(()) => {
                    let _ = std::fs::remove_file(&pack);
                    unpacked += 1;
                }
                Err(error) => {
                    let _ = std::fs::remove_file(&temp);
                    {
                        let mut failed = FAILED_PACKS
                            .lock()
                            .unwrap_or_else(|poison| poison.into_inner());
                        if !failed.contains(&pack) {
                            failed.push(pack.clone());
                        }
                    }
                    tracing::warn!(pack = %pack.display(), error = %error, "解包 JRE Pack200 失败");
                    first_error.get_or_insert_with(|| format!("{}：{error}", pack.display()));
                }
            }
        }
        if unpacked > 0 {
            tracing::info!(unpacked, java_home = %java_home.display(), "已解包 JRE 8 Pack200 归档");
        }
        match first_error {
            Some(error) => Err(format!("JRE Pack200 解包未完成：{error}")),
            None => Ok(()),
        }
    }
}

/// 安装或启动前补齐 JRE 8 布局并解包 `.pack`（Android 生效）。
pub(crate) fn prepare_jre_pack200(java_home: &Path) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        android::unpack_jre_pack200(java_home)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = java_home;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn craft_elf(class: u8) -> Vec<u8> {
        let mut elf = vec![0u8; 0x300];
        elf[..4].copy_from_slice(b"\x7fELF");
        elf[4] = class;
        elf[5] = 1;
        let (section_offset, section_size);
        if class == 2 {
            elf[40..48].copy_from_slice(&0x100u64.to_le_bytes());
            elf[58..60].copy_from_slice(&64u16.to_le_bytes());
            elf[60..62].copy_from_slice(&3u16.to_le_bytes());
            section_offset = 0x100usize;
            section_size = 64usize;
            // symtab section #1
            let s1 = section_offset + section_size;
            elf[s1 + 4..s1 + 8].copy_from_slice(&2u32.to_le_bytes());
            elf[s1 + 24..s1 + 32].copy_from_slice(&0x200u64.to_le_bytes());
            elf[s1 + 32..s1 + 40].copy_from_slice(&24u64.to_le_bytes());
            elf[s1 + 40..s1 + 44].copy_from_slice(&2u32.to_le_bytes());
            elf[s1 + 56..s1 + 64].copy_from_slice(&24u64.to_le_bytes());
            // strtab section #2
            let s2 = section_offset + section_size * 2;
            elf[s2 + 4..s2 + 8].copy_from_slice(&3u32.to_le_bytes());
            elf[s2 + 24..s2 + 32].copy_from_slice(&0x240u64.to_le_bytes());
            elf[s2 + 32..s2 + 40].copy_from_slice(&6u64.to_le_bytes());
            // symbol: st_name=1 ("main"), st_shndx=1, st_value=0x2500
            elf[0x200..0x204].copy_from_slice(&1u32.to_le_bytes());
            elf[0x206..0x208].copy_from_slice(&1u16.to_le_bytes());
            elf[0x208..0x210].copy_from_slice(&0x2500u64.to_le_bytes());
            elf[0x240..0x246].copy_from_slice(b"\0main\0");
        } else {
            elf[32..36].copy_from_slice(&0x100u32.to_le_bytes());
            elf[46..48].copy_from_slice(&40u16.to_le_bytes());
            elf[48..50].copy_from_slice(&3u16.to_le_bytes());
            section_offset = 0x100usize;
            section_size = 40usize;
            let s1 = section_offset + section_size;
            elf[s1 + 4..s1 + 8].copy_from_slice(&2u32.to_le_bytes());
            elf[s1 + 16..s1 + 20].copy_from_slice(&0x200u32.to_le_bytes());
            elf[s1 + 20..s1 + 24].copy_from_slice(&16u32.to_le_bytes());
            elf[s1 + 24..s1 + 28].copy_from_slice(&2u32.to_le_bytes());
            elf[s1 + 36..s1 + 40].copy_from_slice(&16u32.to_le_bytes());
            let s2 = section_offset + section_size * 2;
            elf[s2 + 4..s2 + 8].copy_from_slice(&3u32.to_le_bytes());
            elf[s2 + 16..s2 + 20].copy_from_slice(&0x240u32.to_le_bytes());
            elf[s2 + 20..s2 + 24].copy_from_slice(&6u32.to_le_bytes());
            elf[0x200..0x204].copy_from_slice(&1u32.to_le_bytes());
            elf[0x204..0x208].copy_from_slice(&0x2500u32.to_le_bytes());
            elf[0x20e..0x210].copy_from_slice(&1u16.to_le_bytes());
            elf[0x240..0x246].copy_from_slice(b"\0main\0");
        }
        elf
    }

    #[test]
    fn finds_main_in_elf64_and_elf32() {
        assert_eq!(find_symbol_value(&craft_elf(2), "main"), Some(0x2500));
        assert_eq!(find_symbol_value(&craft_elf(1), "main"), Some(0x2500));
        assert_eq!(find_symbol_value(&craft_elf(2), "other"), None);
        assert_eq!(find_symbol_value(b"not elf", "main"), None);
    }

    #[test]
    fn pack_target_strips_pack_suffix() {
        assert_eq!(
            pack_target(Path::new("/jre/lib/rt.jar.pack")),
            PathBuf::from("/jre/lib/rt.jar")
        );
    }

    #[test]
    fn validates_jar_and_temp_path() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("qmx-jar-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let bad = root.join("bad.jar");
        std::fs::write(&bad, b"not a zip").unwrap();
        assert!(!is_valid_jar(&bad));
        let good = root.join("rt.jar");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&good).unwrap());
        zip.start_file(
            "java/lang/Object.class",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"class").unwrap();
        zip.finish().unwrap();
        assert!(is_valid_jar(&good));
        let temp = unpack_temp_path(&good);
        assert_eq!(temp.parent(), good.parent());
        assert!(temp
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with(".tmp"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn collect_pack_files_only_finds_pack_files() {
        let root = std::env::temp_dir().join(format!("qmx-pack200-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("lib/ext")).unwrap();
        std::fs::write(root.join("lib/rt.jar.pack"), b"x").unwrap();
        std::fs::write(root.join("lib/ext/localedata.jar.pack"), b"x").unwrap();
        std::fs::write(root.join("lib/rt.jar"), b"x").unwrap();
        let mut packs = Vec::new();
        collect_pack_files(&root.join("lib"), 0, &mut packs);
        packs.sort();
        assert_eq!(packs.len(), 2);
        assert!(packs.iter().all(|path| path.extension().unwrap() == "pack"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
