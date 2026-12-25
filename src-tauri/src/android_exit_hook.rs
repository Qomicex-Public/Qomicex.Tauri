// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Android :game 进程退出码回传：在 JLI_Launch 之前给 libjli.so 的 PLT/GOT
//! 打 exit/_exit/_Exit hook，先落盘退出码再用原始 exit_group 结束进程，
//! 绕过 __cxa_finalize 中 libjvm 析构的 SIGSEGV。

#![cfg(target_os = "android")]

use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::Duration;

use jni::objects::{JObject, JString};
use jni::sys::jstring;
use jni::JNIEnv;

static EXIT_FD: AtomicI32 = AtomicI32::new(-1);
static HOOKED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn hooked_exit(code: c_int) -> ! {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if !REPORTED.swap(true, Ordering::SeqCst) {
        let fd = EXIT_FD.load(Ordering::SeqCst);
        if fd >= 0 {
            let mut buffer = [0u8; 24];
            let negative = code < 0;
            let value = code.unsigned_abs();
            let mut len = 0usize;
            let mut digits = [0u8; 16];
            let mut count = 0usize;
            if value == 0 {
                digits[0] = b'0';
                count = 1;
            } else {
                let mut v = value;
                while v > 0 {
                    digits[count] = b'0' + (v % 10) as u8;
                    v /= 10;
                    count += 1;
                }
            }
            if negative {
                buffer[len] = b'-';
                len += 1;
            }
            for i in (0..count).rev() {
                buffer[len] = digits[i];
                len += 1;
            }
            unsafe {
                libc::lseek(fd, 0, libc::SEEK_SET);
                libc::ftruncate(fd, 0);
                libc::write(fd, buffer.as_ptr() as *const c_void, len);
                libc::fsync(fd);
            }
        }
    }
    unsafe {
        libc::syscall(libc::SYS_exit_group, code);
    }
    loop {
        unsafe { libc::pause() };
    }
}

fn fail<T>(message: impl Into<String>) -> Result<T, String> {
    Err(message.into())
}

#[repr(C)]
struct Elf64Dyn {
    tag: i64,
    val: u64,
}

#[repr(C)]
struct Elf64Rela {
    offset: u64,
    info: u64,
    addend: i64,
}

#[repr(C)]
struct Elf64Phdr {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

#[repr(C)]
struct DlPhdrInfo {
    dlpi_addr: usize,
    dlpi_name: *const c_char,
    dlpi_phdr: *const Elf64Phdr,
    dlpi_phnum: u16,
}

impl DlPhdrInfo {
    fn from_libc(info: &libc::dl_phdr_info) -> Self {
        Self {
            dlpi_addr: info.dlpi_addr as usize,
            dlpi_name: info.dlpi_name,
            dlpi_phdr: info.dlpi_phdr as *const Elf64Phdr,
            dlpi_phnum: info.dlpi_phnum,
        }
    }
}

const PT_DYNAMIC: u32 = 2;
const DT_NULL: i64 = 0;
const DT_PLTRELSZ: i64 = 2;
const DT_STRTAB: i64 = 5;
const DT_SYMTAB: i64 = 6;
const DT_RELA: i64 = 7;
const DT_RELASZ: i64 = 8;
const DT_JMPREL: i64 = 23;

fn relocate_addr(addr: u64, base: usize) -> usize {
    let addr = addr as usize;
    if addr >= base {
        addr
    } else {
        base.wrapping_add(addr)
    }
}

fn symbol_name(symtab: usize, strtab: usize, index: u64) -> Option<&'static [u8]> {
    if symtab == 0 || strtab == 0 {
        return None;
    }
    let entry = (symtab as *const u8).wrapping_add((index as usize).checked_mul(24)?);
    let name_offset = unsafe { std::ptr::read_unaligned(entry as *const u32) } as usize;
    if name_offset == 0 || name_offset > 4096 {
        return None;
    }
    let ptr = (strtab as *const u8).wrapping_add(name_offset);
    let mut end = ptr;
    for _ in 0..64 {
        if unsafe { *end } == 0 {
            return Some(unsafe { std::slice::from_raw_parts(ptr, end.offset_from(ptr) as usize) });
        }
        end = end.wrapping_add(1);
    }
    None
}

unsafe fn patch_rela_table(
    base: usize,
    table: u64,
    size: u64,
    symtab: usize,
    strtab: usize,
) -> usize {
    if table == 0 || size == 0 {
        return 0;
    }
    let start = relocate_addr(table, base) as *const Elf64Rela;
    let count = size as usize / std::mem::size_of::<Elf64Rela>();
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let mut patched = 0usize;
    for index in 0..count {
        let rela = unsafe { std::ptr::read_unaligned(start.add(index)) };
        let sym_index = rela.info >> 32;
        let Some(name) = symbol_name(symtab, strtab, sym_index) else {
            continue;
        };
        if name != b"exit" && name != b"_exit" && name != b"_Exit" {
            continue;
        }
        let target = base.wrapping_add(rela.offset as usize) as *mut usize;
        let page = (target as usize) & !(page_size - 1);
        unsafe {
            if libc::mprotect(
                page as *mut c_void,
                page_size,
                libc::PROT_READ | libc::PROT_WRITE,
            ) != 0
            {
                continue;
            }
            std::ptr::write(target, hooked_exit as *const () as usize);
            libc::mprotect(page as *mut c_void, page_size, libc::PROT_READ);
        }
        patched += 1;
    }
    patched
}

struct SearchState {
    needle: &'static str,
    found: bool,
    patched: usize,
}

unsafe extern "C" fn search_callback(
    info: *mut libc::dl_phdr_info,
    _size: usize,
    data: *mut c_void,
) -> c_int {
    let Some(state) = (unsafe { (data as *mut SearchState).as_mut() }) else {
        return 0;
    };
    if state.found {
        return 1;
    }
    if info.is_null() {
        return 0;
    }
    let info = &DlPhdrInfo::from_libc(unsafe { &*info });
    if info.dlpi_name.is_null() || info.dlpi_phdr.is_null() || info.dlpi_phnum == 0 {
        return 0;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(info.dlpi_name) }.to_string_lossy();
    if !name.contains(state.needle) {
        return 0;
    }
    state.found = true;
    let base = info.dlpi_addr;
    let mut dynamic: *const Elf64Dyn = std::ptr::null();
    let mut dynamic_count = 0usize;
    let entry_size = std::mem::size_of::<Elf64Dyn>() as u64;
    for index in 0..info.dlpi_phnum as usize {
        let phdr = unsafe { &*info.dlpi_phdr.add(index) };
        if phdr.p_type == PT_DYNAMIC {
            if phdr.p_memsz < entry_size || phdr.p_vaddr == 0 {
                return 1;
            }
            let Some(addr) = base.checked_add(phdr.p_vaddr as usize) else {
                return 1;
            };
            dynamic = addr as *const Elf64Dyn;
            dynamic_count = (phdr.p_memsz / entry_size) as usize;
            break;
        }
    }
    if dynamic.is_null() || dynamic_count == 0 {
        return 1;
    }
    let mut strtab = 0u64;
    let mut symtab = 0u64;
    let mut jmprel = 0u64;
    let mut pltrelsz = 0u64;
    let mut rela = 0u64;
    let mut relasz = 0u64;
    let entries = unsafe { std::slice::from_raw_parts(dynamic, dynamic_count) };
    for entry in entries {
        if entry.tag == DT_NULL {
            break;
        }
        match entry.tag {
            DT_STRTAB => strtab = entry.val,
            DT_SYMTAB => symtab = entry.val,
            DT_JMPREL => jmprel = entry.val,
            DT_PLTRELSZ => pltrelsz = entry.val,
            DT_RELA => rela = entry.val,
            DT_RELASZ => relasz = entry.val,
            _ => {}
        }
    }
    let strtab = relocate_addr(strtab, base);
    let symtab = relocate_addr(symtab, base);
    let mut patched = unsafe { patch_rela_table(base, jmprel, pltrelsz, symtab, strtab) };
    patched += unsafe { patch_rela_table(base, rela, relasz, symtab, strtab) };
    state.patched = patched;
    1
}

fn patch_library(needle: &'static str) -> Result<usize, String> {
    let mut state = SearchState {
        needle,
        found: false,
        patched: 0,
    };
    unsafe {
        libc::dl_iterate_phdr(
            Some(search_callback),
            &mut state as *mut SearchState as *mut c_void,
        );
    }
    if !state.found {
        return fail(format!("{needle} not found in loaded images"));
    }
    if state.patched == 0 {
        return fail(format!(
            "exit symbol not found in {needle} relocation table"
        ));
    }
    Ok(state.patched)
}

fn wait_and_patch_libjvm() {
    static JVM_HOOKED: AtomicBool = AtomicBool::new(false);
    if JVM_HOOKED.load(Ordering::SeqCst) {
        return;
    }
    for _ in 0..600 {
        if let Ok(patched) = patch_library("libjvm.so") {
            JVM_HOOKED.store(true, Ordering::SeqCst);
            eprintln!("[android-exit-hook] patched libjvm relocations={patched}");
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    eprintln!("[android-exit-hook] libjvm hook not installed within timeout");
}

fn install_hook(java_home: &str, exit_file: &str) -> Result<usize, String> {
    if HOOKED.load(Ordering::SeqCst) {
        return Ok(0);
    }
    let jli_path = format!("{java_home}/lib/libjli.so");
    let jli_c = CString::new(jli_path.as_bytes()).map_err(|e| e.to_string())?;
    let handle = unsafe { libc::dlopen(jli_c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if handle.is_null() {
        return fail(format!(
            "dlopen libjli failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    // 同步预加载 libjvm 并立即修补，避免 JVM 初始化/参数解析失败时退出码丢失。
    let jvm_path = format!("{java_home}/lib/server/libjvm.so");
    let jvm_c = CString::new(jvm_path.as_bytes()).map_err(|e| e.to_string())?;
    // libjli 的 JLI_Launch 通过 dlsym(RTLD_DEFAULT, "JVM_FindClassFromBootLoader") 取 libjvm 符号，
    // 必须以 RTLD_GLOBAL 预加载，RTLD_LOCAL 不会暴露到全局作用域。
    let jvm_handle = unsafe { libc::dlopen(jvm_c.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if jvm_handle.is_null() {
        return fail(format!(
            "dlopen libjvm failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let file_c = CString::new(exit_file.as_bytes()).map_err(|e| e.to_string())?;
    let fd = unsafe {
        libc::open(
            file_c.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
            0o600,
        )
    };
    if fd < 0 {
        return fail(format!(
            "open exit file failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let previous = EXIT_FD.swap(fd, Ordering::SeqCst);
    if previous >= 0 {
        unsafe { libc::close(previous) };
    }
    let patched = patch_library("libjli.so")?;
    let jvm_patched = patch_library("libjvm.so")?;
    HOOKED.store(true, Ordering::SeqCst);
    if jvm_patched == 0 {
        std::thread::Builder::new()
            .name("qomicex-exit-hook".into())
            .spawn(wait_and_patch_libjvm)
            .map_err(|e| format!("spawn libjvm hook watcher: {e}"))?;
    } else {
        eprintln!("[android-exit-hook] patched libjvm relocations={jvm_patched}");
    }
    Ok(patched)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tauri_1app_qomicex_1launcher_GameService_nativeInstallExitHook(
    mut env: JNIEnv,
    _this: JObject,
    java_home: JString,
    exit_file: JString,
) -> jstring {
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
            let java_home: String = env
                .get_string(&java_home)
                .map_err(|e| format!("read javaHome: {e}"))?
                .into();
            let exit_file: String = env
                .get_string(&exit_file)
                .map_err(|e| format!("read exitFile: {e}"))?
                .into();
            let patched = install_hook(&java_home, &exit_file)?;
            eprintln!("[android-exit-hook] installed libjli relocations={patched}");
            Ok(())
        }));
    let message = match outcome {
        Ok(Ok(())) => String::new(),
        Ok(Err(error)) => {
            eprintln!("[android-exit-hook] install failed: {error}");
            error
        }
        Err(_) => {
            eprintln!("[android-exit-hook] panicked");
            "nativeInstallExitHook panicked".to_string()
        }
    };
    env.new_string(message)
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
