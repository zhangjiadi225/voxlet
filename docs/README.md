# Voxlet 文档导航

[English overview](../README.md) · [中文首页](../README.zh-CN.md) · [愿景](VISION.zh-CN.md) · [架构与边界](ARCHITECTURE.md)

Voxlet 把素材编译成能在多端运行的角色和场景。Studio 是用来试用这些能力的网页应用。下面的路径都从当前源码出发，已发布的组件和在线演示可能使用较早版本。

| 目标 | 从这里开始 | 应该检查什么 |
|---|---|---|
| 看一段演出，换角色再试 | [Studio](studio/README.md) · [案例与复用](studio/showcases.md) | 当前角色实际具备哪些动作、挂点和镜头 |
| 比较像素风格 | [十个可播放样例](../examples/styles/README.md) · [可选风格指南](../skills/voxlet-craft/references/styles.md) | 先看用户的要求、参考与已确认的作品，方向未定时再提供选项 |
| 验证智能体能否接手 | [独立创作与交接基准](AGENT_BENCHMARK.md) | 二维和三维分别记录首稿、换人改稿、超时、失败和复核结果 |
| 选择保存方式 | [工程与输出](studio/export.md) | 需要交给别人继续改，还是只交付画面 |
| 直接在代码里使用 | [组件示例](../README.zh-CN.md#快速开始) · [平台接入](../skills/voxlet-usage/references/host-integration.md) | 播放组件与可选编译能力的区别 |
| 制作或修改角色 | [素材制作](../skills/voxlet-craft/SKILL.md) · [实体创作](AUTHORING.md) · [精灵图切分](SPRITE_PLAN.md) | 源稿、修订、修改权限和检查结果 |
| 编排动画和粒子 | [动作曲线与时间轴](MOTION.md) · [跟随、接触和描线](MOTION_LINKS.md) · [环境与材质](STAGING.md) | 关键帧、场景时钟、显现和消散 |
| 从图片搭建世界 | [分割与补绘](MODEL_PLANES.md) · [粒子世界](PARTICLE_WORLDS.md) · [实时试改](LIVE_WORLD_EDITS.md) | 部件归属、版本和分区更新 |
| 让智能体在世界中持续生活 | [从一句话到可扩展的世界](../skills/voxlet-craft/references/agent-worlds.md) · [查找和占用位置](PARTICLE_WORLDS.md#find-and-reserve-a-site) | 区分已发布状态、当前姿态和可回放的输入 |
| 只分享一段动画 | [局部修复和独立导出](SPRITE_PLAN.md#share-selected-drawings) | 核对选中的画面、停留时间和可公开的标记 |
| 让智能体控制角色 | [实时控制](AGENT_RUNTIME.md) · [动作](ANIMATION.md) · [特效](EFFECTS.md) | 观察的是哪个会话，指令是否生效，谁负责推进时间 |
| 扩展角色表演、部件点选和互动重播 | [三阶段方案](plans/live-performance/plan.md) · [实施清单](plans/live-performance/todo.md) · [实测结果](plans/live-performance/results.md) | 哪些已能调用、还要验证什么、什么时候值得改资产格式 |
| 运行工具 | [命令参考](../skills/voxlet-usage/references/cli-reference.md) · [官方示例](../examples/) | 以本地 `voxlet <command> --help` 和 `voxlet schema --list` 为准 |
| 看性能数据 | [渲染基准](BENCHMARK_REPORT.zh-CN.md) · [创作容量](AUTHORING_CAPACITY.md) | 测试硬件、输入、分辨率、失败和重试 |

旧任务的基线与验收数据见[历史记录](archive/README.md)。
