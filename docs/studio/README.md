# Studio 使用指南

[文档导航](../README.md) · [案例](showcases.md) · [工程与输出](export.md)

Studio 是 Voxlet 的引擎演示和试用入口。用户可以替换角色、试动作、观察效果和导出结果。智能体可以读取相同的源稿、分镜和引擎检查结果，在其他宿主中复现。

## 先试一次

1. 选择三维 VoxBot，在「动作」中试用维修师或王城卫士。卸下某件装备会留下空挂点，恢复默认会重新采用素材自己的选择。
2. 在案例库点击「九尾 · 双星加冕」试播。选择「套用到当前素材」保留机器人和它的装备。选「打开案例副本」则保留案例原有角色。
3. 在分镜中修改一次粒子的颜色，重播后观察。用「另存副本」留在本机，用「下载工程」交给另一台设备。只需粒子时可[提取独立效果](export.md)。
4. 要改一件衣服，打开「创作 → 局部改色 → 云端邮差 · 双人组」，按照[源稿示例](../../examples/authoring/airmail/README.md)只修改左侧围巾。单独的播放包通常无法提供这类部件归属。

## 让助手看到相同的内容

- 顶栏的 MCP（供智能体调用工具的协议）面板展示当前场景信息和连接配置。原生命令 `voxlet mcp` 拥有独立会话。需要让助手复查同一场景时，提供相应的素材及分镜，或使用[网页宿主的实时控制接口](../AGENT_RUNTIME.md)。
- 复现一次观察时记录素材、演员、动作、毫秒位置及镜头。先读取实际播放包的 `voxlet inspect --summary --json` 结果。检查画面使用 `voxlet render-qa`，检查动作和特效触发时间使用[精确时钟](../ANIMATION.md#export-at-exact-event-times)。
- 含源稿的工程保留部件归属和保护规则。需要审批的修改仍交回原工程确认。只允许本机查看的素材可以保存在本地副本中。

## 本地运行

在仓库根目录执行以下开发流程。需要 Node.js 22 的近期版本、pnpm、Rust、`wasm32-unknown-unknown` 目标，以及与 `Cargo.lock` 对应的 `wasm-bindgen`。

```sh
pnpm install --frozen-lockfile
pnpm run build:ts
cargo build --locked -p voxlet-ffi --target wasm32-unknown-unknown --features web-compiler
wasm-bindgen --target web --out-dir apps/studio/wasm target/wasm32-unknown-unknown/debug/voxlet_ffi.wasm
pnpm --filter @voxlet/studio dev
```

上述命令直接启动开发服务器，不会重新生成演示内容。完整演示的预备步骤见[仓库说明](../../README.zh-CN.md)。开发页面需要 WebGPU（浏览器图形接口）进行实时绘制。静态预览只能用于看参考画面。页面能显示预览图，并不能证明编译器已加载。需要检查源稿编辑时，请加载带 `web-compiler` 的版本。
