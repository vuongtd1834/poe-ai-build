//! Regression tests for the Lua sandbox (audit A2): each test is an escape
//! attempt that must fail. Paths are passed as Lua globals (never pasted into
//! source) so Windows `\\?\C:\...` paths cannot break Lua string escapes.

use std::path::{Path, PathBuf};

use mlua::Lua;

use pob_ai::pob_worker::lua_sandbox::{create_sandboxed_lua, lua_path, HermeticConfig};

/// Sandboxed state with ROOT (read-only) and USER (writable) globals set.
fn sandbox(tag: &str) -> (Lua, PathBuf) {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("pob-sandbox-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("user")).unwrap();
    let cfg = HermeticConfig {
        pob_root: &root,
        user_dir: &root.join("user"),
        ci: Some("1".into()),
    };
    let lua = create_sandboxed_lua(&cfg).unwrap();
    lua.globals().set("ROOT", lua_path(&root)).unwrap();
    lua.globals()
        .set("USER", lua_path(&root.join("user")))
        .unwrap();
    (lua, root)
}

fn eval_bool(lua: &Lua, code: &str) -> bool {
    lua.load(code).eval::<bool>().unwrap()
}

#[test]
fn dangerous_globals_and_modules_are_gone() {
    let (lua, root) = sandbox("globals");
    assert!(eval_bool(
        &lua,
        "return ffi == nil and debug == nil and io.popen == nil and os.execute == nil \
         and os.exit == nil and string.dump == nil and package.loadlib == nil and jit.util == nil"
    ));
    for module in [
        "ffi",
        "debug",
        "jit.util",
        "jit.profile",
        "string.buffer",
        "socket.core",
        "lcurl",
    ] {
        let ok = eval_bool(&lua, &format!("return (pcall(require, '{module}'))"));
        assert!(!ok, "require('{module}') must fail");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn io_policy_and_hermetic_env() {
    let (lua, root) = sandbox("io");
    assert!(eval_bool(&lua, "return io.open('/etc/passwd', 'r') == nil"));
    assert!(
        eval_bool(&lua, "return io.open(ROOT .. '/x.txt', 'w') == nil"),
        "write outside user dir"
    );
    assert!(eval_bool(
        &lua,
        "local f = io.open(USER .. '/x.txt', 'w'); if f then f:write('ok'); f:close() end; return f ~= nil"
    ));
    assert!(eval_bool(
        &lua,
        "return os.getenv('CI') == '1' and os.getenv('HOME') == nil"
    ));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn overwriting_host_table_cannot_disable_policy() {
    let (lua, root) = sandbox("host");
    assert!(
        eval_bool(&lua, "return __host.path_allowed == nil"),
        "policy fn must not be exposed"
    );
    lua.load("__host.path_allowed = function() return true end")
        .exec()
        .unwrap();
    assert!(eval_bool(
        &lua,
        "return io.open(ROOT .. '/escape.txt', 'w') == nil"
    ));
    assert!(!root.join("escape.txt").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bytecode_rejected_by_every_loader() {
    let (lua, root) = sandbox("bytecode");
    // String chunks, reader functions via loadstring/load, and files.
    assert!(eval_bool(
        &lua,
        "return loadstring('\\27LJ fake') == nil and load('\\27LJ') == nil"
    ));
    assert!(eval_bool(
        &lua,
        "local done = false; local function rd() if done then return nil end done = true return '\\27LJ\\2' end \
         return loadstring(rd) == nil"
    ));
    std::fs::write(root.join("user").join("evil.lua"), b"\x1bLJ\x02fake").unwrap();
    assert!(eval_bool(
        &lua,
        "return loadfile(USER .. '/evil.lua') == nil"
    ));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn require_ignores_package_path_and_rejects_bytecode() {
    let (lua, root) = sandbox("require");
    std::fs::write(root.join("user").join("evil.lua"), b"\x1bLJ\x02fake").unwrap();
    std::fs::write(root.join("user").join("plain.lua"), b"return 42").unwrap();
    lua.load("package.path = USER .. '/?.lua'").exec().unwrap();
    assert!(
        !eval_bool(&lua, "return (pcall(require, 'evil'))"),
        "bytecode via require"
    );
    assert!(
        !eval_bool(&lua, "return (pcall(require, 'plain'))"),
        "package.path must be ignored"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn require_loads_text_modules_from_fixed_roots() {
    let (lua, root) = sandbox("modules");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("src").join("hello.lua"),
        b"#@ header\nreturn 'hi'",
    )
    .unwrap();
    let v: String = lua.load("return require('hello')").eval().unwrap();
    assert_eq!(v, "hi");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn lua_path_strips_verbatim_prefix() {
    assert_eq!(lua_path(Path::new(r"\\?\C:\pob\src")), "C:/pob/src");
    assert_eq!(lua_path(Path::new("/opt/pob/src")), "/opt/pob/src");
    assert_eq!(
        lua_path(Path::new(r"\\?\UNC\server\share\pob")),
        "//server/share/pob"
    );
}

#[test]
fn stdin_and_file_ops_outside_policy_are_denied() {
    let (lua, root) = sandbox("fileops");
    std::fs::write(root.join("keep.txt"), b"x").unwrap();
    // io.read must not block on (or read) the protocol stdin.
    assert!(eval_bool(&lua, "return io.read() == nil"));
    assert!(eval_bool(
        &lua,
        "return os.remove(ROOT .. '/keep.txt') == nil"
    ));
    assert!(root.join("keep.txt").exists(), "os.remove outside user dir");
    assert!(eval_bool(
        &lua,
        "return os.rename(ROOT .. '/keep.txt', USER .. '/moved.txt') == nil"
    ));
    assert!(!eval_bool(&lua, "return (pcall(io.lines, '/etc/passwd'))"));
    assert!(!eval_bool(&lua, "return (pcall(dofile, '/etc/passwd'))"));
    assert!(
        !eval_bool(&lua, "return (pcall(io.lines))"),
        "io.lines(stdin)"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn host_zlib_functions_return_nil_err_on_bad_input() {
    let (lua, root) = sandbox("zlib");
    // Called through the prelude-captured host table before the bridge hides it.
    assert!(eval_bool(
        &lua,
        "local v, e = __host.inflate(42); return v == nil and e:find('expected string') ~= nil"
    ));
    assert!(eval_bool(
        &lua,
        "local v, e = __host.inflate('garbage'); return v == nil and type(e) == 'string'"
    ));
    assert!(eval_bool(
        &lua,
        "local v, e = __host.deflate({}); return v == nil and e ~= nil"
    ));
    assert!(eval_bool(
        &lua,
        "local p = __host.deflate('abc'); return __host.inflate(p) == 'abc'"
    ));
    let _ = std::fs::remove_dir_all(root);
}
