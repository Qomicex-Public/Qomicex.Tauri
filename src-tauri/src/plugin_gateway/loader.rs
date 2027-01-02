// Copyright (C) 2026 Qomicex Launcher Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use wasmtime::{Engine, Linker, Module, Store};

use crate::plugin_gateway::config;

/// WASM 插件实例（保持链接与 store 状态）
pub struct WasmPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub permissions: Vec<String>,
    pub store: Store<PluginData>,
    pub instance: wasmtime::Instance,
}

/// Store 内保存的插件数据（Host API 需要访问）
pub struct PluginData {
    pub plugin_id: String,
    invalid: bool,
    budget: usize,
    limits: wasmtime::StoreLimits,
    db_path: Option<PathBuf>,
    db: HashMap<String, String>,
    pending: HashMap<String, String>,
}

const MOBILE: bool = cfg!(target_os = "android");
const FUEL: u64 = 10_000_000;
const MAX_DB: usize = 1024 * 1024;
const MAX_VALUE: usize = 64 * 1024;
const MAX_KEY: usize = 256;

fn read_bounded(path: &Path, limit: usize) -> anyhow::Result<Vec<u8>> {
    if !MOBILE {
        return Ok(std::fs::read(path)?);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(bytes.len() <= limit, "plugin file exceeds size limit");
    Ok(bytes)
}

impl PluginData {
    fn new(plugin_id: String, root: Option<&Path>) -> anyhow::Result<Self> {
        let db_path = root.map(|root| root.join(format!("plugin-{plugin_id}.json")));
        let db = match &db_path {
            Some(path) if path.try_exists()? => {
                serde_json::from_slice(&read_bounded(path, MAX_DB)?)?
            }
            _ => HashMap::new(),
        };
        Ok(Self {
            plugin_id,
            invalid: false,
            budget: MAX_DB,
            limits: wasmtime::StoreLimitsBuilder::new()
                .memory_size(64 * 1024 * 1024)
                .memories(1)
                .table_elements(10_000)
                .tables(4)
                .build(),
            db_path,
            db,
            pending: HashMap::new(),
        })
    }

    // 一次导出成功后才替换数据库，避免 trap 留下部分写入。
    fn commit(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.invalid, "invalid guest input");
        let Some(path) = &self.db_path else {
            self.db.extend(self.pending.drain());
            return Ok(());
        };
        if self.pending.is_empty() {
            return Ok(());
        }
        let mut next = self.db.clone();
        next.extend(std::mem::take(&mut self.pending));
        anyhow::ensure!(next.len() <= 4096, "too many plugin keys");
        let bytes = serde_json::to_vec(&next)?;
        anyhow::ensure!(bytes.len() <= MAX_DB, "plugin database exceeds quota");
        let root = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("missing database directory"))?;
        std::fs::create_dir_all(root)?;
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        std::io::Write::write_all(&mut file, &bytes)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        self.db = next;
        Ok(())
    }
}

fn guest_string(
    caller: &mut wasmtime::Caller<'_, PluginData>,
    ptr: i32,
    len: i32,
    max: usize,
) -> anyhow::Result<String> {
    let start = usize::try_from(ptr)?;
    let size = usize::try_from(len)?;
    anyhow::ensure!(!MOBILE || size <= max, "plugin input exceeds limit");
    let end = start
        .checked_add(size)
        .ok_or_else(|| anyhow::anyhow!("invalid range"))?;
    let memory = caller
        .get_export("memory")
        .and_then(|e| e.into_memory())
        .ok_or_else(|| anyhow::anyhow!("missing memory"))?;
    // 宿主函数的复制和日志开销不计入 Wasmtime 的指令预算。
    if MOBILE {
        let remaining = caller
            .data()
            .budget
            .checked_sub(1024 + size)
            .ok_or_else(|| anyhow::anyhow!("host call budget exceeded"))?;
        caller.data_mut().budget = remaining;
    }
    let bytes = memory
        .data(&*caller)
        .get(start..end)
        .ok_or_else(|| anyhow::anyhow!("invalid guest range"))?;
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

pub struct PluginRuntime {
    engine: Engine,
    plugins: HashMap<String, WasmPlugin>,
}

impl PluginRuntime {
    pub fn new() -> anyhow::Result<Self> {
        let engine = Engine::new(wasmtime::Config::new().consume_fuel(MOBILE))?;
        Ok(Self {
            engine,
            plugins: HashMap::new(),
        })
    }

    #[cfg(any(desktop, test))]
    pub fn scan_and_load(&mut self) -> anyhow::Result<()> {
        self.scan(&config::plugins_dir(), None, &HashMap::new())
    }

    fn scan(
        &mut self,
        dir: &Path,
        db: Option<&Path>,
        states: &HashMap<String, String>,
    ) -> anyhow::Result<()> {
        self.plugins.clear();
        if !dir.try_exists()? {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir)? {
            if let Err(error) = entry
                .map_err(anyhow::Error::from)
                .and_then(|entry| self.scan_entry(entry, db, states))
            {
                tauri_log!("plugin", "skipping plugin: {error:#}");
            }
        }
        Ok(())
    }

    fn scan_entry(
        &mut self,
        entry: std::fs::DirEntry,
        db: Option<&Path>,
        states: &HashMap<String, String>,
    ) -> anyhow::Result<()> {
        let path = entry.path();
        let name = entry.file_name();
        let Some(id) = name.to_str() else {
            return Ok(());
        };
        if !entry.file_type()?.is_dir()
            || id.starts_with('.')
            || id.ends_with('.')
            || id.contains("..")
            || id.contains(".bak-")
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            || states.get(id).is_some_and(|state| state == "disabled")
        {
            return Ok(());
        }
        let wasm = path.join("plugin.wasm");
        if !wasm.is_file() {
            return Ok(());
        }
        let manifest: serde_json::Value =
            serde_json::from_slice(&read_bounded(&path.join("manifest.json"), MAX_DB)?)?;
        if manifest["id"].as_str() != Some(id)
            || !manifest["layers"]
                .as_array()
                .is_some_and(|layers| layers.iter().any(|v| v == "l3"))
        {
            return Ok(());
        }
        let permissions = manifest["permissions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        self.load_plugin(
            id.to_owned(),
            manifest["name"].as_str().unwrap_or(id).to_owned(),
            manifest["version"].as_str().unwrap_or("0.0.0").to_owned(),
            permissions,
            read_bounded(&wasm, 16 * 1024 * 1024)?,
            db,
        )
        .map_err(|e| anyhow::anyhow!("{id}: {e:#}"))?;
        tauri_log!("plugin", "loaded WASM plugin: {id}");
        Ok(())
    }

    fn load_plugin(
        &mut self,
        id: String,
        name: String,
        version: String,
        permissions: Vec<String>,
        wasm_bytes: Vec<u8>,
        db: Option<&Path>,
    ) -> anyhow::Result<()> {
        let module = Module::new(&self.engine, &wasm_bytes)?;

        let mut linker: Linker<PluginData> = Linker::new(&self.engine);

        // ---- Host API：log ----
        linker.func_wrap(
            "qomicex",
            "log",
            |mut caller: wasmtime::Caller<'_, PluginData>,
             _level: i32,
             msg_ptr: i32,
             msg_len: i32| {
                let Ok(msg) = guest_string(&mut caller, msg_ptr, msg_len, 4096) else {
                    caller.data_mut().invalid = true;
                    return Ok(());
                };
                tauri_log!("plugin:log", "{msg}");
                Ok(())
            },
        )?;

        // ---- Host API：http_fetch ----
        linker.func_wrap(
            "qomicex",
            "http_fetch",
            |_caller: wasmtime::Caller<'_, PluginData>,
             _url_ptr: i32,
             _url_len: i32,
             _method_ptr: i32,
             _method_len: i32,
             _body_ptr: i32,
             _body_len: i32,
             _out_ptr: i32| {
                // 暂返回 -1（失败），前端可通过代理 API 直接请求
                Ok(-1)
            },
        )?;

        // ---- Host API：instance_list ----
        linker.func_wrap(
            "qomicex",
            "instance_list",
            |_caller: wasmtime::Caller<'_, PluginData>, _out_ptr: i32| Ok(-1),
        )?;

        // ---- Host API：db_set ----
        linker.func_wrap(
            "qomicex",
            "db_set",
            |mut caller: wasmtime::Caller<'_, PluginData>,
             key_ptr: i32,
             key_len: i32,
             val_ptr: i32,
             val_len: i32| {
                let Ok(key) = guest_string(&mut caller, key_ptr, key_len, MAX_KEY) else {
                    caller.data_mut().invalid = true;
                    return Ok(());
                };
                let Ok(value) = guest_string(&mut caller, val_ptr, val_len, MAX_VALUE) else {
                    caller.data_mut().invalid = true;
                    return Ok(());
                };
                caller.data_mut().pending.insert(key, value);
                Ok(())
            },
        )?;

        // ---- Host API：db_get ----
        linker.func_wrap(
            "qomicex",
            "db_get",
            |mut caller: wasmtime::Caller<'_, PluginData>,
             key_ptr: i32,
             key_len: i32,
             out_ptr: i32,
             out_cap: i32|
             -> wasmtime::Result<i32> {
                if out_ptr < 0 || out_cap < 0 {
                    return Ok(-1);
                }
                let Ok(key) = guest_string(&mut caller, key_ptr, key_len, MAX_KEY) else {
                    caller.data_mut().invalid = true;
                    return Ok(-1);
                };
                let mem = caller
                    .get_export("memory")
                    .and_then(|e| e.into_memory())
                    .ok_or_else(|| anyhow::anyhow!("missing memory"))?;
                let (bytes, data) = mem.data_and_store_mut(&mut caller);
                let val = data
                    .pending
                    .get(&key)
                    .or_else(|| data.db.get(&key))
                    .map(String::as_bytes)
                    .unwrap_or_default();
                let n = val.len().min(out_cap as usize);
                let start = out_ptr as usize;
                let Some(out) = bytes.get_mut(start..start + n) else {
                    return Ok(-1);
                };
                out.copy_from_slice(&val[..n]);
                Ok(n as i32)
            },
        )?;

        // ---- Host API：get_plugin_id（辅助） ----
        linker.func_wrap(
            "qomicex",
            "get_plugin_id",
            |mut caller: wasmtime::Caller<'_, PluginData>,
             out_ptr: i32,
             out_cap: i32|
             -> wasmtime::Result<i32> {
                let mem = caller.get_export("memory").and_then(|e| e.into_memory());
                let pid = caller.data().plugin_id.clone();
                let mem = match mem {
                    Some(m) => m,
                    None => return Ok(-1),
                };
                if out_ptr < 0 || out_cap < 0 {
                    return Ok(-1);
                }
                let bytes = pid.into_bytes();
                let n = bytes.len().min(out_cap as usize);
                if mem
                    .write(&mut caller, out_ptr as usize, &bytes[..n])
                    .is_err()
                {
                    return Ok(-1);
                }
                Ok(n as i32)
            },
        )?;

        let mut store = Store::new(&self.engine, PluginData::new(id.clone(), db)?);
        if MOBILE {
            store.limiter(|data| &mut data.limits);
        }
        // Wasmtime 26 的 out_of_gas 在 Windows MSVC 上会跨不可展开的 ABI 触发进程退出。
        if MOBILE {
            store.set_fuel(FUEL)?;
        }
        let instance = linker.instantiate(&mut store, &module)?;
        store.data_mut().commit()?;

        self.plugins.insert(
            id.clone(),
            WasmPlugin {
                id,
                name,
                version,
                permissions,
                store,
                instance,
            },
        );
        Ok(())
    }

    pub fn info_response(&self, id: &str) -> serde_json::Value {
        match self.get_plugin(id) {
            Some(plugin) => serde_json::json!({
                "id": plugin.id,
                "name": plugin.name,
                "version": plugin.version,
                "permissions": plugin.permissions,
                "status": "loaded"
            }),
            None => serde_json::json!({ "error": "plugin not found" }),
        }
    }

    pub fn invoke_response(&mut self, id: &str, export: &str) -> serde_json::Value {
        match self.call_export(id, export) {
            Ok(result) => serde_json::json!({ "ok": true, "result": result }),
            Err(e) => serde_json::json!({ "error": e.to_string() }),
        }
    }

    pub fn get_plugin(&self, id: &str) -> Option<&WasmPlugin> {
        self.plugins.get(id)
    }

    pub fn plugin_count(&self) -> usize {
        self.plugins.len()
    }

    pub fn plugin_ids(&self) -> impl Iterator<Item = &str> {
        self.plugins.keys().map(|s| s.as_str())
    }

    /// 调用插件导出的函数（如 on_load / on_unload / get_manifest）
    pub fn call_export(&mut self, id: &str, name: &str) -> anyhow::Result<serde_json::Value> {
        let plugin = self
            .plugins
            .get_mut(id)
            .ok_or_else(|| anyhow::anyhow!("plugin not found"))?;

        if MOBILE {
            plugin.store.set_fuel(FUEL)?;
        }
        plugin.store.data_mut().invalid = false;
        plugin.store.data_mut().budget = MAX_DB;
        plugin.store.data_mut().pending.clear();
        // 尝试 () -> ()
        if let Ok(f) = plugin
            .instance
            .get_typed_func::<(), ()>(&mut plugin.store, name)
        {
            f.call(&mut plugin.store, ())?;
            plugin.store.data_mut().commit()?;
            return Ok(serde_json::json!({ "ok": true }));
        }
        // 尝试 () -> i32
        if let Ok(f) = plugin
            .instance
            .get_typed_func::<(), i32>(&mut plugin.store, name)
        {
            let ret = f.call(&mut plugin.store, ())?;
            plugin.store.data_mut().commit()?;
            return Ok(serde_json::json!({ "ok": true, "result": ret }));
        }
        Err(anyhow::anyhow!("no export named {name}"))
    }
}

#[cfg(target_os = "android")]
impl qomicex_backend::EmbeddedPluginRuntime for PluginRuntime {
    fn reload(&mut self, states: &HashMap<String, String>) -> Result<(), String> {
        self.scan(
            &config::plugins_dir(),
            Some(&config::plugin_db_dir()),
            states,
        )
        .map_err(|e| e.to_string())
    }

    fn loaded_plugins(&self) -> Vec<String> {
        self.plugin_ids().map(str::to_owned).collect()
    }

    fn plugin_info(&self, id: &str) -> serde_json::Value {
        self.info_response(id)
    }

    fn invoke(&mut self, id: &str, export: &str) -> serde_json::Value {
        self.invoke_response(id, export)
    }
}

#[cfg(all(test, desktop))]
mod tests {
    use super::*;

    const MODULE: &[u8] = br#"(module
        (import "qomicex" "db_set" (func $set (param i32 i32 i32 i32)))
        (import "qomicex" "db_get" (func $get (param i32 i32 i32 i32) (result i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "keyvalue")
        (func (export "save") i32.const 0 i32.const 3 i32.const 3 i32.const 5 call $set)
        (func (export "read") (result i32)
            i32.const 0 i32.const 3 i32.const 32 i32.const 5 call $get)
        (func (export "invalid") i32.const 0 i32.const 3 i32.const 3 i32.const 65537 call $set)
        (func (export "outside") i32.const 0 i32.const 3 i32.const 65535 i32.const 5 call $set)
        (func (export "grow") (result i32) i32.const 1024 memory.grow)
        )"#;

    fn install(dir: &Path, id: &str) {
        let path = dir.join(id);
        std::fs::create_dir_all(&path).unwrap();
        let manifest = serde_json::json!({"id":id, "layers":["l3"]});
        std::fs::write(path.join("manifest.json"), manifest.to_string()).unwrap();
        std::fs::write(path.join("plugin.wasm"), MODULE).unwrap();
    }

    #[test]
    fn traps_do_not_block_the_next_call() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("db");
        install(root.path(), "one");
        let mut runtime = PluginRuntime::new().unwrap();
        runtime
            .scan(root.path(), Some(&db), &HashMap::new())
            .unwrap();

        for name in ["invalid", "outside"] {
            assert!(runtime.call_export("one", name).is_err());
        }
        assert_eq!(runtime.call_export("one", "grow").unwrap()["result"], 1);
        assert_eq!(runtime.call_export("one", "read").unwrap()["result"], 0);
    }

    #[test]
    fn rescan_isolates_plugins_and_preserves_committed_values() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let db = dir.join("db");
        for id in ["one", "two", "broken", "one.bak-1", ".pending"] {
            install(dir, id);
        }
        std::fs::write(dir.join("broken/manifest.json"), "{").unwrap();
        let mut runtime = PluginRuntime::new().unwrap();
        runtime.scan(dir, Some(&db), &HashMap::new()).unwrap();
        assert_eq!(runtime.plugin_count(), 2);
        runtime.call_export("one", "save").unwrap();
        assert_eq!(runtime.call_export("two", "read").unwrap()["result"], 0);
        drop(runtime);
        let mut runtime = PluginRuntime::new().unwrap();
        runtime.scan(dir, Some(&db), &HashMap::new()).unwrap();
        assert_eq!(runtime.call_export("one", "read").unwrap()["result"], 5);
        std::fs::remove_file(dir.join("one/plugin.wasm")).unwrap();
        runtime
            .scan(
                dir,
                Some(&db),
                &HashMap::from([("two".into(), "disabled".into())]),
            )
            .unwrap();
        assert_eq!(runtime.plugin_count(), 0);
    }
}
