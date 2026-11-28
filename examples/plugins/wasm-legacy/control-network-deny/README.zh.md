# WASM Core Module 网络拒绝插件

类别：WASM core module 控制决策插件。

这个示例用于网络动作控制。当 `[network_control]` gray 规则精确命中 INET `connect <ip:port>` 目标时，daemon 会把 seccomp notification 延后给插件 worker。该示例返回拒绝决策，使目标连接收到 `EPERM`。daemon 不检查 socket type，因此这里不应把目标限定描述为 TCP。

文件：

- `plugin.toml`：插件 manifest。
- `deny-network.wat`：WebAssembly Text artifact。

相关 ABI 说明见 [WASM Core Module ABI](../../../../docs/zh/reference/plugin-api/wasm_core_module.md) 和 [控制决策 ABI](../../../../docs/zh/reference/plugin-api/control_decider.md)。
