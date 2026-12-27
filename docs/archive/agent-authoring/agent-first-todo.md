# 核心开发清单

[问题与证据](agent-first-plan.md) · [真实委托与验收方法](acceptance.md)

**本轮范围为 Agent（智能体）独立创作所需的引擎与工具。** 基线为主线 `d64f4ba`，改动位于本地分支 `feat/agent-first-authoring`。十项开发与对照工作已执行。勾选只表示对应工作已完成，候选作品仍按各工程的审批规则处理。完整记录见[实测报告](results.md)。

| 范围 | 实现 | 实测结果 |
| --- | --- | --- |
| T01、T10 | [分组输入](../../../examples/authoring/inspector/agent-inputs.mjs)、[验收方法](acceptance.md) | 两版 × 两种授权 × 六项委托，另有 4 轮反馈、2 轮补测。逐轮保留失败和耗时 |
| T02、T03 | [公开操作及示例](../../../crates/voxlet-cli/src/commands/schema/authoring/drivers.rs)、[参数与限制](../../../skills/voxlet-craft/references/driver-edits.md) | E2 可从公开说明完成。显式零和清除后恢复非零动作轨已分开验证 |
| T04、T05 | [模拟器回执](../../../crates/voxlet-sim/src/receipt.rs)、[按目标回读](../../../crates/voxlet-cli/src/commands/mcp/loop_tools/receipts.rs) | E3 过期对象从误报已应用 1 条变为 0 条，合法对象可核对过渡与最终姿态 |
| T06、T07 | [隔离现场取图](../../../crates/voxlet-cli/src/commands/mcp/render.rs)、[多帧与原图核对](../../../crates/voxlet-cli/src/commands/mcp/entity/images.rs) | E4 定位 300 毫秒局部偏差。现场及下一帧均与未取图对照一致 |
| T08 | [单实例预览](../../../crates/voxlet-authoring/src/repository/scene/preview.rs)、[双人对照](../../../examples/authoring/inspector/preview.mjs) | E5 两轮保留另一实例和二维版本。过度收小的方案未通过，合规候选待人工审图 |
| T09 | [可重开的像素配方](../../../crates/voxlet-cli/src/commands/mcp/recipe.rs)、[工程交接](../../AUTHORING.md#hand-off-editable-work) | E6 新会话接手并仅改第二闪。原版工具组一份默认镜头变化，固定取景已复核 |

## 第一批　消除已确认的信息错误

- [x] **T01 · 小 · 无前置　留一轮真实基线。** 在 `examples/authoring/inspector/` 与 `scripts/authoring/` 现有样例旁准备验收输入。按手册 E1–E6 留存首版画面、失败、纠偏、交付和未核验项。区分只用 MCP（智能体工具协议）与也有命令行、文件访问能力的两组环境。检查人只给目标和素材，不能在记录中补做 Agent 漏掉的步骤。
- [x] **T02 · 中 · T01　对齐普通试改能力。** 核对 `voxlet-authoring/src/portable.rs`、`voxlet-compiler/src/entity/edit.rs`、`voxlet-cli/src/commands/schema/authoring.rs` 和 `mcp/entity.rs`。对六项缺失能力逐项核对字段、适用表现、版本升级条件、锁和不可写范围。能通过普通试改执行的要可发现，受限能力列清渠道。给出每项最小合法例和非法例，检验真实解析与公布规则相符。不得为追求枚举相等开放内部操作。
- [x] **T03 · 小 · T02　从公开说明完成一次编辑。** 修改建议落点为 `commands/mcp/loop_tools.rs` 的 `author-entity` 指引和 `skills/voxlet-craft`。先读现有源版本及可用能力，按需求选一个小例。Agent 在不读引擎源码时完成 E2。老工具只能执行部分操作时，应能说明缺失项并保留可用成果。

**检查点一**　普通试改、受约束的校准提案和内部操作有明确区分。把工具声明里的字段拼错、放错表现或指向锁定对象会得到可定位的拒绝。旧工程无需升级即可继续使用原能力。

- [x] **T04 · 中 · T01　让执行结果来自模拟器。** 核对 `voxlet-sim/src/lib.rs`、`preview.rs`、`commands/mcp/loop_tools.rs`。先处理播放片段与设置挂件。复用实际目标解析和写入分支，避免在工具侧复制一套规则。检查目标不存在、片段缺失、挂件选项非法、合法空操作、合法重复触发与混合多目标。兼容旧调用方，不能悄悄把跳过改成成功。
- [x] **T05 · 中 · T04　提供能用于下一次决策的回执。** 复用 `voxlet-sim/src/observation.rs`、`lib.rs` 的播放观测与 `commands/mcp.rs`。按指令序号返回实际对象、状态及原因。区分请求动作、实际动作和过渡。复用现有预检失败时不执行整批的行为，运行中部分命中逐项报告。读回执时不得再推进时间。用 E3 证明错误输入和超时重试不会伪造成功。

**检查点二**　让 Agent 仅凭返回内容判断该改目标、等待下一帧、恢复版本还是停止。输入数、接受数、实际改变数、已观测结果分别可解释。既有宽松调用兼容性另列。

- [x] **T06 · 中 · T01　取图与改时间隔离。** 在 `commands/mcp.rs` 的 `call_render_view` 核对单帧、多帧、六视图和临时昼夜参数。先复用 `voxlet-authoring/src/playback.rs`、`voxlet-sim/src/observation.rs`。只读取图对原现场无副作用。有意改变时间仍通过显式指令进行。旧调用中发现对取图副作用的依赖时，先提供兼容说明。用 E4 对照成功、失败和逆序取图。
- [x] **T07 · 中 · T06　让 Agent 看见发生变化的那几帧。** 复用 `commands/entity/review.rs` 的图像与采样信息、`commands/mcp/entity.rs` 的图片附带路径和现有拼图能力。显示基线与候选、相同时刻与角度、实际动作和缺失图。优先尝试现有逐次取图，若看不到或成本过高，再增加按索引取原图或紧凑拼图。用 E4 让第一张相同、后续帧不同，检查有无漏判。

**检查点三**　工具读到的状态与画面可对应。只看当前帧、从源重放、正式候选图各自标明来源。观测前后时钟、临时预览、相机、有效参数和下一步结果一致。

## 第二批　先证明现有路径在哪一步不够

- [x] **T08 · 中 · T03、T05、T07　原场景的单实例改动。** 先用 `scene/observation.rs`、`repository/scene.rs`、`portable/session.rs`、`commands/entity/scene.rs` 跑 E5。先试固定版本和不同资产别名。若 Agent 无法在接受前比较原版与候选，仅为只读场景检查增加临时替换指定实例的能力。绑定基础场景、候选、目标和视角。预览失败不改场景，不把未审核候选伪装为正式来源。
- [x] **T09 · 小 · T03、T07　作品交接。** 先通过 `skills/voxlet-craft`、`skills/voxlet-usage`、`docs/AUTHORING.md` 统一最小交付内容，沿用原工程版本与证据。让下一会话在没有先前聊天内容时完成 E6。单纯缺源就保留配方和原始输入，只有现有数据无法恢复目标与限制时才加简短说明。禁止重建第二套版本系统。
- [x] **T10 · 小 · T08、T09　重做盲测并决定下一批。** 同一模型、素材、工具权限与成本上限，比较 E1–E6 初次与修补后结果，记录哪一次用户必须亲自纠错。按失败归因选择下一项。对照图相同却结论不同，先查评测。画面确实退化，再进入对应素材或引擎模块。

**检查点四**　给出能重开的作品、复核图和实际失败记录。能通过既有接口完成的项以样例和指引收尾。未通过的项要列明最小失败输入、预期结果、实际结果和负责模块。分开记录未实现、已实现未验证、已验证和仍待审。

工作区测试 418 项通过，原生编译功能另跑 25 项通过。静态检查、三个核心开发包、两种网页编译配置及本地图形渲染复核通过。实际审批、发布和应用集成不在本次工作范围内。
