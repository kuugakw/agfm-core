# `agfm-core-ffi` C ABI 预览

这是 `agfm-core-protocol` JSON 信封之上的一层**可选、极小的 C ABI**，方便非 Rust 宿主直接加载动态库 /
静态库而不需要手写 Rust FFI。它不是新的协议、存储层或安全沙箱，`publish = false`，不单独发布到 crates.io；独立版本
`0.1.0` 表示 ABI 预览起点。0.11.3 的核心与协议 v10 已发布，不改变这层 C ABI 的预览状态。

头文件在 [`include/agfm_core_ffi.h`](include/agfm_core_ffi.h)，导出六个函数：

| 函数 | 作用 |
|---|---|
| `agfm_protocol_version()` | 返回编译时的线协议版本（0.11.3 为 `10`）；不等于 ABI 版本 |
| `agfm_engine_open(path, out_error)` | 打开全权 `EngineMemory` |
| `agfm_scoped_engine_open(path, token, out_error)` | 打开令牌作用域 `ScopedEngineMemory` |
| `agfm_engine_execute_json(engine, request, out_len)` | 提交一个协议 JSON 请求，返回协议 JSON 响应 |
| `agfm_engine_free(engine)` | 释放句柄；`NULL` 无操作 |
| `agfm_string_free(text)` | 释放本库分配的任何字符串；`NULL` 无操作 |

## 所有权与错误

- 所有字符串均为 NUL 结尾 UTF-8。`out_len`（可传 `NULL`）写入**不含最终 NUL** 的字节数。
- `agfm_engine_execute_json` 成功或协议失败都返回非空字符串，调用方必须用 `agfm_string_free` 释放；
  协议错误在 JSON 的 `ok:false` / `error` 中，不会变成 C `NULL`。
- FFI 误用（空句柄、`request == NULL`、非法 UTF-8）返回简单 JSON
  `{"ok":false,"error":"..."}`，不是带 `protocol_version` 的协议信封。非 NULL 的空字符串是协议层坏 JSON，
  会返回带 `protocol_version` 的 `invalid_command` 错误信封。
- `*_open` 成功返回非空句柄并把 `*out_error` 置为 `NULL`；失败返回 `NULL`，若 `out_error` 非空则写入
  新分配的 UTF-8 错误字符串（用 `agfm_string_free` 释放）。`out_error` 本身可传 `NULL`。
- 句柄和字符串必须只释放一次；调用方不得释放仍由库持有的内存，也不得在 `agfm_engine_free` 后继续使用句柄。
- 调用方必须传入有效的 NUL 结尾指针；C 无法验证悬空指针或缓冲区长度。

## 线程与安全边界

- 同一句柄不可并发调用：`execute_json` 需要独占借用，库不提供锁。不同句柄可按宿主自行同步使用。
- Rust 侧捕获 FFI 边界 panic；正常协议 / 打开错误会转成上面描述的返回值。panic 不应发生，捕获只是兜底。
- 全权句柄等同于宿主全权 `EngineMemory`，不是安全沙箱；只持令牌时使用受限打开函数。受限句柄只覆盖
  核心权限内的知识与 Episode 单条命令及 `write_batch`（v6 图操作仅经该批次），宿主管理命令返回 `permission_denied`。
- 这仍不是操作系统级隔离：同进程内其它代码仍可能直接访问 workspace 文件或加载全权库。没有认证、线程池、
  异步泵、回调或 ABI 版本协商；升级协议 / ABI 前宿主需要重新编译并对接。

## 构建与接入

从仓库根目录：

```bash
cargo build -p agfm-core-ffi --locked
```

产物位于 `target/debug`（release 同理）：Windows 为 `agfm_core_ffi.dll`（及导入库）和
`agfm_core_ffi.lib`（staticlib），Linux 为 `libagfm_core_ffi.so` / `libagfm_core_ffi.a`，
macOS 为 `libagfm_core_ffi.dylib` / `libagfm_core_ffi.a`。本仓库主要在 Windows 验证；macOS / Linux
产物名称按平台惯例，未在本轮验证。

非 Rust 宿主的零依赖烟测（Python 3 标准库 `ctypes`，构建 cdylib 后运行）：

```bash
cargo build -p agfm-core-ffi --locked
python protocol/ffi/tests/c_abi_smoke.py
# 可选：python protocol/ffi/tests/c_abi_smoke.py path/to/agfm_core_ffi.dll
```

脚本从真实动态库调用 `agfm_protocol_version`、全权打开、`status`、空句柄误用、同 workspace 第二句柄失败和
坏令牌受限打开，检查 JSON、`out_len`、NUL 结尾及字符串释放。Windows `target/debug/agfm_core_ffi.dll`
已实际通过；它仍不是 C 编译器测试，也没有覆盖 Linux / macOS 或新增 CI 任务。

Rust C ABI 测试还覆盖了 NULL 请求、非 UTF-8 请求 / 路径 / token、缺失 token、`out_error` / `out_len`
可传 NULL，以及坏请求后同一句柄继续执行 `status`。这些是文档内可定义的错误返回；悬空 / 重复释放、并发使用同一
句柄等调用方责任仍不能用普通测试证明，详见 [`benchmarks/TEST_AUDIT.md`](../../benchmarks/TEST_AUDIT.md)。

宿主引入 [`include/agfm_core_ffi.h`](include/agfm_core_ffi.h)，链接动态库或静态库后即可调用。最小流程：

```c
char *error = NULL;
AgfmEngine *engine = agfm_engine_open("path/to/workspace", &error);
if (!engine) {
    /* error is heap-allocated when non-NULL */
    agfm_string_free(error);
    return;
}
size_t len = 0;
char *reply = agfm_engine_execute_json(
    engine,
    "{\"protocol_version\":10,\"op\":\"status\"}",
    &len
);
/* reply is a NUL-terminated JSON object; len excludes the NUL */
agfm_string_free(reply);
agfm_engine_free(engine);
```

JSON 请求、响应、错误码与版本规则见 [协议参考](../../docs/PROTOCOL.md)；本 crate 本身不写 workspace 文件，
由同进程的 `agfm-core` 完成存储与恢复。
