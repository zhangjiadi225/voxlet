# Voxlet 必须补什么，才能让 Agent 独立完成创作

2026-12-27　｜　[主线 d64f4ba](https://github.com/zhangjiadi225/voxlet/commit/d64f4ba812a4042b41f4d4191d990a60fdc879a2)　｜　[开发顺序](agent-first-todo.md)　｜　[验收任务](acceptance.md)

本文记录改动前的项目判断。当前实现、两版独立创作情况和未完成的审核见[实测报告](results.md)。

## 1. 先用一句用户要求判断项目还缺什么

> “南面看过去，左边那台机器人第二次挥手轻一点。第一次、另一台和二维版本都别动。做完给我看。之后我还想继续改。”

**Agent First（由智能体负责理解意图、操作工具、检查作品并继续修改）在 Voxlet 里的判断标准，是用户能把上面这句话作为完整的技术委托。** 用户提供目标、素材和审美反馈，必要时作出取舍和审批。用户不用找零件编号、算关节角度、逐帧定位、读错误日志或者把上次对话重新讲一遍。

Agent 负责把“轻一点”变成可比较的候选，主动找更好的做法。Voxlet 负责提供它无法凭语言可靠推断的事实，包括什么能改、画面来自哪里、这次到底改了什么、哪些地方没被破坏，以及哪个结果可以交付。[项目愿景第 3、4 节](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/docs/VISION.zh-CN.md)已规定源文件、跨表现复用和反馈的分工。

**本轮建议先修三个已能从源码指出的断点。** 工具漏报编辑能力、无效指令被计为已应用、取样看图可能改变待检现场。然后用真实委托检验两个结果。Agent 能否在原场景证明只改了所需部分，以及另一次会话能否接着改。后两项先复用已有工程能力，遇到可复现的断点再扩接口。

### 已有基础应该保留

| Agent 要解决的问题 | 主线已经给了什么 | 还不能据此断言什么 |
|---|---|---|
| 从零制作，或沿用输入素材 | [创作指南](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/skills/voxlet-craft/SKILL.md)按复杂度路由。小型像素图可直接写配方，图片、分层和网格有各自的转换路径 | 播放文件包含原始绘制意图，或者单张图的遮挡面有可靠答案 |
| 找到正确对象和它的源 | [素材检索](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/repository/catalog.rs#L14-L53)区分已声明动作、实际可播动作、可编辑性、已核准动作。[实体查询](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/query.rs#L25-L100)支持部件、像素、粒子区域、动作和轨迹 | 名字相似的动作能互换，画面左侧等于角色自身的左侧 |
| 约束修改并恢复 | [版本工程](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/repository/mod.rs#L29-L126)已有固定规则、历史、操作编号、试改、接受、丢弃和恢复。[候选评估](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/guard/repair.rs#L104-L144)区分未检查、缺少目标、拒绝与通过 | 工具成功返回就等于质量合格，或已经得到视觉批准 |
| 检查成品 | [场景观测](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/scene/observation.rs#L138-L181)能给出动作、时刻、位置和采样证据。[渲染证据](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/repository/evidence.rs#L33-L68)可关联画面与具体产物 | 个别帧合格足以说明整段运动自然，或已证明视觉质量 |

## 2. 三个必须优先修的断点

### ① 引擎会做，Agent 却未必知道怎样请求

Agent 通常先读取 MCP（智能体发现和调用工具的协议）给出的输入说明。部分调用方会据此先校验参数。CLI（本地命令行）与 MCP 最终共用实体操作分发，但前面的工具说明会影响 Agent 能否构造请求。

- [当前创作模块的能力声明](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/portable.rs#L18-L44)列出 9 个 `key_ops`（源编辑操作）。[创建与历史查询](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/entity/operations.rs#L179-L185)可返回它们。
- [普通试改的操作枚举](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/schema/authoring.rs#L266-L290)在这 9 项里只列了增、改、删关键帧。缺少 `upsert_param`、`upsert_driver`、`remove_driver`、`upsert_morph_target`、`remove_morph_target`、`set_appearance_track`，分别涉及参数、驱动、局部形变和离散外观。
- [底层编辑代码](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-compiler/src/entity/edit.rs#L514-L594)确实处理这些操作。[MCP 工具定义](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp/entity.rs#L8-L22)直接引用上述输入说明。[专门的校准提案](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/schema/authoring.rs#L395-L419)另行允许其中两项，不能混作普通试改。现有 [author-entity 创作指引](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp/loop_tools.rs#L854-L869)主要引导读取第二、三版源规范。

**要补的结果**是让 Agent 只读公开说明就能为当前版本写出合法的最小修改，知道目标部件、适用表现、单位、范围和失败原因。逐项对齐可公开操作、工具输入、示例和实际解析。若某项只允许特定路径使用，能力声明应说明边界。保留校准审批与源锁。这里确认的是声明不一致，未推断所有客户端都会拒绝请求。

### ② Agent 发了指令，却拿不到可信的执行结果

具体反例是让不存在的角色播放 `wave.r`。[指令入口](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp/loop_tools.rs#L483-L589)先用解析后的请求数量设置 `applied`（已应用数量），再做预检并调用模拟器。[预检代码](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-sim/src/preview.rs#L41-L95)只对部分指令严格校验。[播放动作](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-sim/src/lib.rs#L558-L573)找不到角色时直接跳过。[装配挂件](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-sim/src/lib.rs#L987-L1022)也有跳过分支。因此上层可以收到成功和数量 1，却没有目标开始挥手。

**要补的结果**是让模拟器按实际执行分支报告目标与结果。区分收到、拒绝、跳过、已改变、已处于目标状态，播放过渡则标记等待观测。广播按实际对象返回。保留原有宽松入口的兼容行为，先给 Agent 的请求提供明确回执。一个动作即使被接受，也要从[实际播放观测](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-sim/src/lib.rs#L1462-L1505)取到请求动作、最终动作、时钟与过渡，才可声称它已播放。要声称“挥了两次”，还须检查手部轨迹。

若回复中断，先读当前状态再决定重试。重新播放动作可能重置时钟，重复发射可能产生两个结果。能从工程操作编号恢复的写入，沿用原有事务，不把每条临时播放指令都做成工程版本。

### ③ Agent 为了看清结果，可能把正在看的东西改了

先给前臂一个临时预览，再让 Agent 看 200、300、400 毫秒三张图。[当前取图工具](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp.rs#L1118-L1123)对指定时间直接操作活动模拟器，[多帧分支](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp.rs#L1177-L1196)逐个重设时间。[重置逻辑](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-sim/src/lib.rs#L1569-L1599)会清除骨骼预览、重建角色并重新推进。Agent 可能看不到刚试的姿势，下条命令还会从最后一个采样时刻开始。

还有一个独立问题。[实体渲染](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/entity/review.rs#L330-L383)生成多角度、多时刻的图像和证据，但 [MCP 封装](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp/entity.rs#L52-L81)只尝试附上第一张图。其余图片有路径，能访问本地文件的 Agent 可以自己去读。只收到第一张时，不能假定已经看过第五张。

**要补的结果**是把“看当前帧”“从已知初态按时刻重放”“明确改变播放位置”分开。先复用[独立重放](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/playback.rs#L139-L174)。没有足够输入重建临时预览时，明确返回只能看当前帧。成功、失败、倒序取样都不能改变现场。多帧先返回带时刻和视角的对照图，允许取回指定原帧，沿用原有图像标识。没有实际交付的图要标明缺失，不能默认为视觉通过。

## 3. 两个决定作品质量的必备结果

### ④ 能在原场景证明改对了，且没改坏别处

回到第一句委托。[双人场景](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/examples/authoring/inspector/duet-solid.json#L4-L30)中 `mira` 与 `echo` 都引用同一份 `unit`。先用[南向镜头的水平投影](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/scene/observation.rs#L48-L70)确定左边对象，然后固定实例标识。换镜头看时不能重新挑左边的对象。

[动作源](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/examples/authoring/inspector/entity.json)里右前臂两次摆动的峰值分别在 300、500 和 700、900 毫秒。第二次从正负 32° 缩到正负 26° 可以作为一个试改，是否有效由解码后的手部轨迹和画面判断。只动三维时用[局部轨道](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-compiler/src/entity/tracks/edit.rs#L44-L89)保护二维。`local: true` 隔离的是一种表现，两个引用该表现的实例仍可能同时受影响。

因此，原场景保留，候选只替换选定实例的引用，另一个实例固定在旧修订。先比较两次摆幅、回位、手与灯的间距、二维版本和另一实例，再展示前后对照。只允许改第二次时，第一段的动作必须保持原样。对“轻一点”的主观部分，保留用户选择，不把一个角度写死成质量标准。

[已保存场景只解析已确认修订](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/repository/scene.rs#L11-L46)，这是应保留的约束。[内存会话能读取候选](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/portable/session.rs#L208-L216)，[多源组合](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-authoring/src/scene/mod.rs#L112-L145)也有基础。先验证能否通过已有公开路径把旧版本和候选放在同场比较。若必须先接受候选或手工拼装临时工程，再补只读的候选替换预览。预览不得写入正式场景、继承审批或修改活动版本。

### ⑤ Agent 换一次会话，作品依然能接着改

简单像素图能直接交给 [`voxlet_craft_pixel`](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp.rs#L1658-L1713) 生成。当前入口接收内联配方，可写出 `.vxc`（可播放场景），结果含动作名和质量指标。如果只留下场景，下一轮想改某一帧的色块，就失去了当初的调色板和点阵配方。命令行已经可以[直接从配方文件制作](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/craft_pixel.rs#L54-L78)，第一步只需把保存配方写进制作流程。

复杂工程优先保留原有版本目录、源数据块、素材引用、操作编号、固定规则及实际评审图。只给一个 `.vxpack`（编译资产包）时应声明可播放范围，不能声称已经恢复了源图层。[保存场景](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp/loop_tools.rs#L320-L410)会选择性保留相机、昼夜、驻留动作和装备。它没有承诺保存每条临时指令和完整创作历史。

**要补的结果**是一次交接后，另一个没有聊天记录的 Agent 能回答“基于哪份源、用户要求保留什么、哪个候选待审、还有哪些未验证”，并完成下一次局部修改。已有版本、产物和证据编号直接引用。只有用户意图和未决事项无法从工程恢复时，才补简短的交接说明。先验证现有目录与说明是否够用，暂缓新文件格式、第二份历史库和长期对话存储。

最终检查针对实际交付文件。[内存场景校验](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp.rs#L610-L629)与[磁盘成品检查](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/check.rs#L25-L98)各有范围。交付场景或包前仍需 `voxlet check` 成功，并检查 `voxlet render-qa` 生成的真实渲染图。当前工具环境无法完成某项时如实报告待验。需要具名批准的项目保留原审批规则，[校准提案仍须独立人工确认](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/crates/voxlet-cli/src/commands/mcp/entity.rs#L34-L51)。

## 4. 以真实创作结果决定下一轮开发

首批用[六个委托](acceptance.md)覆盖从零创作、沿用素材、局部修改、失败纠偏、审美反馈和换会话续作。先记录现有工具能完成几件，再修前三个断点，按同条件复测。任务只给目标和素材，不能把答案、操作顺序和内部编号提前交给 Agent。

[已有容量记录](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/docs/AUTHORING_CAPACITY.md#L23-L28)证明了具体脚本的覆盖范围。[已有画质报告](https://github.com/zhangjiadi225/voxlet/blob/d64f4ba/docs/plans/p1-acceptance.md#L11-L13)也明确记录了数值通过后仍有软边和细线跳变。要判断 Agent 能不能做出好作品，需同时查看首次可用结果、反复改动后保真、真实画面质量、用户补救次数及交接可用性。没有真实任务数据前，无法给出成功率或承诺工期。

**继续开发的依据**是重复出现的创作失败。选错对象就查来源映射，错误自信就查回执与画面证据，能完成但回复太大就查取样方式，证据正确而画面仍粗糙再定位素材、采样或渲染。不要一开始就新增通用编排框架、整套自定义语言、统一评分模型或强制所有素材走复杂版本工程。

---

以上问题对应 2026-12-27 的开发前基线，文中源码链接固定到主线 `d64f4ba`。另查的 `528cc5f` 同样缺少上述 6 项普通试改操作。实现范围见[开发清单](agent-first-todo.md)，运行结果与限制见[实测报告](results.md)。
