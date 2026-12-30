# Voxlet examples · 官方示例

These examples use the repository’s [MIT license](../LICENSE). The [community showcase](../showcase/NOTICE.md) has separate terms. Keep the source and recipes for edits. An app plays the compiled `.vxc` file.

本目录的示例采用 [MIT 许可](../LICENSE)。[社区展示素材](../showcase/NOTICE.md)另有使用限制。请保留源稿和配方，应用播放的是编译出的 `.vxc` 场景。

| Goal · 目标 | Start here · 从这里开始 |
| --- | --- |
| Play a first sprite or import a sprite sheet · 播放像素角色或导入精灵表 | [React quick start](../README.md#quick-start) · [中文示例](../README.zh-CN.md#快速开始) |
| Build a scene from a reusable pack · 从素材包制作场景 | [Jiuwei · 九尾](packs/shanhai-dex/creatures/jiuwei/scene.json) · [Pack](packs/shanhai-dex/creatures/jiuwei/pack.vxpack) |
| Convert a mesh · 导入三维模型 | [Juniper · 杜松狐](../apps/studio/public/samples/juniper.glb) · [Mesh conversion](../docs/CLI.md#6-voxlet-bake-mesh) |
| Recolor two actors independently · 两个角色共用画稿并独立改色 | [Airmail · 云端邮差](authoring/airmail/README.md) |
| Try guarded edits · 按约束修改源稿 | [Inspector](authoring/inspector/) · [Walkthrough · 操作步骤](../docs/AUTHORING.md#first-run) |
| Browse art styles and layered characters · 查看风格和分层角色 | [Style studies · 风格示例](styles/README.md) · [山海经](packs/shanhai-dex/) |

## Build Jiuwei · 编译九尾

From the repository root with Rust installed, run the following commands. The last command needs a GPU. Inspect the day and night images before sharing.

安装 Rust 后，在仓库根目录运行下列命令。最后一条需要图形设备。分享前请查看日景和夜景渲染图。

```sh
cargo build --locked -p voxlet-cli
target/debug/voxlet build examples/packs/shanhai-dex/creatures/jiuwei/scene.json --out target/jiuwei.vxc
target/debug/voxlet check target/jiuwei.vxc
target/debug/voxlet inspect target/jiuwei.vxc --summary --json
target/debug/voxlet render-qa target/jiuwei.vxc --out target/jiuwei-qa
```

Use the actor and clip IDs from `inspect` in [playback commands](../docs/INTEGRATION.md). 在应用中使用 `inspect` 返回的角色和动作标识。[命令参考](../docs/CLI.md)
