"""Offline reproduction using the existing Store, serializer and transaction code."""
from pathlib import Path
import subprocess
import tempfile

deps = Path("target/debug/deps")
modules = ["handle", "backup_tx", "versioned", "persist"]
src = "\n".join(f'#[path="{(Path("src/store")/(m+".rs")).resolve().as_posix()}"] mod {m};' for m in modules)
src += r"""
mod backend { pub mod error { pub trait Coded {fn code(&self) -> &'static str;} } }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Fixture { enabled: bool }
impl versioned::Versioned for Fixture {
    const VERSION: u32 = 1;
    const FILE: &'static str = "fixture.json";
    fn migrate(doc: serde_json::Value, _:u32) -> serde_json::Value {doc}
}
fn main() {
    let dir=std::env::current_dir().unwrap();
    let store = handle::Store::<Fixture>::open(&dir);
    store.update(|_| Fixture{enabled:false}).unwrap();
    let gate = handle::lock_persistence();
    store.flush_locked().unwrap();
    let restored = Fixture{enabled:true};
    let bytes = versioned::encode(&restored).unwrap();
    backup_tx::commit_file_ops(&dir, &[("fixture.json", Some(bytes))], 1).unwrap();
    store.update_locked(|_| restored).unwrap();
    // Deterministically beat the debounced writer. Same as a queued update
    // acquiring the persistence gate before the writer.
    store.update_locked(|_| Fixture{enabled:false}).unwrap();
    store.flush_locked().unwrap();
    drop(gate);
    let memory = store.get().enabled;
    drop(store);
    let disk = versioned::load::<Fixture>(&dir).0.enabled;
    println!("A -> restore B -> A -> flush -> reopen: memory={memory} disk={disk}");
    assert!(!memory && disk, "audit baseline changed, check for fix");
}
"""
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    source = root / "race.rs"
    source.write_text(src, encoding="utf8")
    exe = root / "race.exe"
    args = []
    for name in ["serde", "serde_json"]:
        lib = max(deps.glob("lib"+name+"-*.rlib"), key=lambda p:p.stat().st_mtime)
        args += ["--extern",f"{name}={lib}"]
    subprocess.run(["rustc","--edition=2021","-Awarnings","-L",f"dependency={deps}",
                    *args,str(source),"-o",str(exe)],check=True)
    subprocess.run([str(exe)],cwd=root,timeout=10,check=True)
