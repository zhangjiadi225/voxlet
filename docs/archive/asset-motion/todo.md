# 资产与动作系统实施清单

按[实施方案](plan.md)执行。**P0（第一批 A–F）已完成 19/19 项实现及[开发环境验收](p0-acceptance.md)。** 每组的验收点保留为后续验证和回退依据。[P1 合并清单](#p1-实施清单)已按[网页开发验收范围](p1-acceptance.md)完成 28/28 项。移动设备未验收，正式美术审批留在本机。P2 历史存储为 0/3 项。

[使用示例](../../AUTHORING.md#independent-motion-keys)覆盖从插键到会话保存。主要新增文件包括[独立轨道](../../../crates/voxlet-compiler/src/entity/tracks.rs)、[插改删操作](../../../crates/voxlet-compiler/src/entity/tracks/edit.rs)、[采样时间](../../../crates/voxlet-authoring/src/playback/sampling.rs)、[姿态查询](../../../crates/voxlet-ffi/src/runtime/pose.rs)、[工作台检视](../../../apps/studio/src/features/timeline/useActorInspection.ts)和[姿态面板](../../../apps/studio/src/features/timeline/ActorPosePanel.tsx)。

下文的编译器、创作、模拟、格式、渲染、跨端分别指 `crates/voxlet-{compiler,authoring,sim,format,gpu,ffi}/src/` 下对应目录。协议指 `packages/protocol/src/`，工作台指 `apps/studio/src/`。测试文件相对所属模块的根目录。未实施项中标为“新增”的文件名是建议位置。

## 时间与观测

### A 让三维角色按毫秒定位

- [x] **A1 小，无前置**。在模拟 `skeleton.rs`、`lib.rs` 提取唯一的采样时间结果。对 1200 毫秒的单次、循环和往返动作，输入 1200 毫秒分别得到 1200、0、1200，往返到 1300 时得到 1100。另测离散采样频率。
- [x] **A2 中，依赖 A1**。在模拟 `packet.rs`、`lib.rs`、协议 `index.ts` 加入按角色与毫秒定位的命令和可选时间字段。旧按帧请求继续可用。未知角色返回明确结果，暂停拖动不推进其他角色。
- [x] **A3 中，依赖 A2**。在跨端 `runtime/mod.rs`、`targets/wasm.rs`、网页 `packages/web/src/VoxletStage.tsx` 传递请求与实际动作、采样时间和过渡进度。旧调用方可忽略新字段，切换角色后不会复用此前的返回值。

**A 验收** — 交换首轨与次轨、去掉首轨全部键、播放只有静态几何的动作。进度和定位结果保持一致。旧的按图像帧定位仍能精确切图。

### B 分开静态统计与动态姿态

- [x] **B1 中，依赖 A1**。在模拟 `observation.rs`、`lib.rs`、跨端 `runtime/particles.rs` 读取本次已求得的姿态。取挂点和部分点的世界坐标，同一采样连续查询两次返回一致且不重复产生事件。
- [x] **B2 中，依赖 B1、A3**。在跨端 `runtime/mod.rs`、`runtime/particles.rs`、`targets/wasm.rs`、`runtime/tests.rs` 增加按角色查询。混合卡片与多表面的场景可以准确选取，换包、跳转、换角色后无错误的前帧差值。
- [x] **B3 中，依赖 B2**。在网页 `VoxletStage.tsx`、工作台 `App.tsx`、`features/viewport/StageViewport.tsx`、`features/timeline/TimelineDock.tsx` 更新选中对象与展示。三维显示毫秒和姿态，二维继续显示图像帧，缺失数据有原因，迟到的结果不能覆盖新选择。

**B 验收** — 用方案第 3 节双角色方法交换时间，检查局部姿态交换、静态点数不变。分别检查暂停、过渡、同一帧号重载不同资产、无上次样本和工作台导出。关闭详情时不做全量点遍历。

## 独立关键帧

### C 建立兼容的源文档

- [x] **C1 小，无前置**。用编译器 `tests/source_blocks.rs`、创作 `tests/repository.rs` 固定旧源、小文档和分块文档的读取结果、版本标识与历史恢复。保留第 1 版路径清单样例。
- [x] **C2 中，依赖 C1**。在编译器 `entity.rs`、`entity/document.rs`、`entity/source.rs`、`entity/product.rs` 统一新旧版本分派和构建报告。旧文档无新增空字段，内外版本不符、未知版本或坏块均拒绝。新能力未接通前不开放公共写入。
- [x] **C3 中，依赖 C2**。在编译器 `entity/document.rs`、`entity/tracks.rs`、`entity.rs` 和 `tests/author_tracks.rs` 实现独立角度轨道的校验、求值与无损转换。覆盖整圈、端点、锁、限位、重复键、目标冲突、键预算和归一化时间精度冲突。

**C 验收** — 读取旧示例不改变版本标识。仅转换右前臂后逐一比对 13 个节拍和每段中点。任一非法输入均在产生可确认候选前报出动作、部件和时间。

### D 插键并生成可播放结果

- [x] **D1 中，依赖 C3**。在编译器 `entity/edit.rs`、`entity/tracks/edit.rs`、`tests/author_tracks.rs` 增加插入、更新、删除。首次编辑只转换目标数组。循环端点联动，旧操作遇已转换轨道明确拒绝覆盖。
- [x] **D2 中，依赖 C3**。在编译器 `pipelines/surface/rig.rs`、`pipelines/sprite/parts.rs`、`tests/author_tracks.rs`、`tests/author_pixels.rs` 接入独立轨道。按第 5 版场景解码，右前臂 250 毫秒约 24°，原节拍各层像素、源图位置、上臂键数及表面点一致。
- [x] **D3 中，依赖 D1、D2**。在编译器 `entity/product.rs`、`entity/product/incremental.rs`、创作 `tests/session.rs` 限定依赖与失效范围。对照纯动作、改父轴、改点集合和动作混合编辑。增量与完整构建结果等价，无法证明复用安全时回退完整编译。

**D 验收** — 对示例执行插入、更新和删除，逐次比较解码后的姿态与二维帧映射。纯动作编辑不重复采样静态几何。确认路径仍允许独立完整重编译。保留原有图像保持键前、键时和键后三组结果。

### E 接入检查、确认与恢复

- [x] **E1 中，依赖 D1、D2**。在创作 `query.rs`、`playback.rs`、`playback/motion.rs`、`guard/readiness.rs` 统一查询时间和驱动关节集合。报告区分节拍、源键与额外采样，仍覆盖子部件继承运动、末端和循环接缝。
- [x] **E2 中，依赖 E1**。在创作 `guard/mod.rs`、`guard/evaluate.rs`、`guard/repair.rs`、`tests/goals.rs`、`tests/repair.rs` 增加编辑影响与覆盖判定。构造只在 250 毫秒违反规则的样例，要求能检出，修复指向真实键或显式插入请求。原第 3 拍的规则仍在 300 毫秒执行。
- [x] **E3 中，依赖 D3、E2**。在创作 `repository/transaction.rs`、`portable/session.rs`、`tests/repository.rs`、`tests/session.rs` 处理新版候选。试改、失败、重启和重复请求不污染活动版本。确认重新计算，过期版本、坏产物和缺少必要审批都不能通过。

**E 验收** — 以旧版项目试改一次后放弃，再试改并确认，重开后恢复原版。核对源标识、检查结论、历史、旧场景固定引用和未确认候选。原生项目和可移植会话采用相同的操作语义。

### F 开放编辑入口和三维变换

- [x] **F1 中，依赖 E3**。在命令行 `crates/voxlet-cli/src/commands/` 下的 `entity.rs`、`entity/operations.rs`、`schema/authoring.rs` 以及协议 `authoring.ts`、`tools.ts` 同步版本、操作、错误与能力声明。命令行与工具调用接受同一请求，未知操作不会被降级成旧写入。
- [x] **F2 中，依赖 F1**。在协议 `authoringSession.ts`、`index.ts`、`packages/web/src/authoring.ts`、`packages/react-native/src/compiler.ts`、`docs/AUTHORING.md` 接入按时间编辑及持久化示例。接入方能判定读写能力，同一候选在两端重开后结果一致。

**F2 验收** — 从命令行和可移植会话分别插入同一个前臂关键帧，确认右前臂 14 键、上臂 13 键、原检查仍通过，重开后两边版本标识一致。

- [x] **F3 中，依赖 D2、E2**。在编译器 `entity/tracks.rs`、`entity/document.rs`、`pipelines/surface/rig.rs`、`tests/author_tracks.rs` 增加限定三维表现的局部位移、旋转和缩放。验证非原点父关节、不同尺寸、非法四元数、非正缩放与单轴限制。先限定内部调用。
- [x] **F4 中，依赖 F2、F3、B3**。在创作 `guard/evaluate.rs`、`playback/motion.rs`、协议 `authoring.ts`、命令行 `commands/schema/authoring.rs`、创作 `tests/playback.rs` 补齐三维变换能力声明与检查。验证过渡、挂点、姿态预览和逆向运动学后的观测，明确二维表现没有被改动。

**F 验收** — 先交付 F1–F2 的单轴链路，再开放 F3–F4。用第 1 节操作从外部请求走完编辑、保存、播放、检查和回退。旧宿主仍可以播放兼容场景。工作台先支持查看定位，完整曲线编辑器不列入本批次。

## P1 实施清单

按[合并方案](plan.md#5-p1-可复用动作和多视角角色)拆为 5 批、7 组、28 项。原 G–J 的 13 项保留编号，新增 L、M、N 共 15 项。K1–K3 留给 P2。小项预计涉及 1–2 个主要文件，中项约 3–5 个，路径列主要落点。每项完成时附对应改动和验证证据，检查点不另计数。命令行路径相对 `crates/voxlet-cli/src/`，网页和移动端分别相对 `packages/web/src/` 和 `packages/react-native/src/`。

| 批次 | 任务 | 首个可交付结果 | 可并行工作 |
| --- | --- | --- | --- |
| 1 | L1–L5，5/5 | 锁定校准条件，关闭叠图后判断画面 | G1、H1 可同时开始 |
| 2 | G1–G3、H1–H4，7/7 | 迁移动作和修复快速动作分别交付 | H3–H4 只影响可编辑导入 |
| 3 | M1–M7，7/7 | 同时驱动表情与转头，多相机独立回放 | M1 后可开始 I1，M7 不依赖形变格式 |
| 4 | I1–I3、J1–J3，6/6 | 发布稀疏表情，单独验收显隐和材质 | J3 与 N3 可分开交付 |
| 5 | N1–N3，3/3 | 对比原画、受限试改、人工确认和恢复 | L5 后即可出 N1 报告 |

勾选表示完成本轮网页开发检查。L1、L5 的本机素材与对照数据只用于验证制作流程和数值指标。M7、J2 不含移动端验收。N3 只在独立测试副本执行确认与恢复，正式候选保持待审。任何勾选都不代表画质通过美术审批。

### L 多视角原画对齐与视觉试作

- [x] **L1 小，依赖 B3、F4**。在 `examples/authoring/` 新增有授权的半身角色样例与校准清单，选用可编辑的命名点和辅助骨。固定原图标识、姿态、镜头、光照、点预算和设备。记录正面与左右 30°、60°、90° 的未修正画面和成本。另存左右 45° 验收图，禁止用作修正键。
- [x] **L2 中，依赖 L1**。在工作台 `features/viewport/StageViewport.tsx`、新增 `features/viewport/calibration/`、`features/inspector/InspectorPanel.tsx` 和 `registries/inspectorRegistry.ts` 增加独立参考图层、透明度、锚点、锁定与解锁。核对正交镜头、裁切、留边和像素缩放。两点重合、左右颠倒或锚点被遮挡时提示修正，调整窗口后同一标记仍对齐。
- [x] **L3 中，依赖 L2、E3**。在创作 `repository/files.rs`、`repository/evidence.rs`、`portable/session.rs`、`scene/archive.rs` 和工作台 `App.tsx` 保存独立的校准修订及引用。离线重开复原锁定条件。换图、换模型或改镜头后原证据失效，过期加载不得覆盖新选择。缺图可重联，不影响原包播放。只换参考图时播放产物不变。

**L3 检查点** — 同一角色正侧面各锁定一次，关闭项目后重开。切到另一个角色再切回，检查图像、标记、镜头和版本。旧草稿不得借用新图确认。

- [x] **L4 中，依赖 L3、F4**。在 `examples/authoring/` 的样例、工作台 `features/timeline/useActorInspection.ts` 和 `features/timeline/ActorPosePanel.tsx` 用现有独立轨道制作固定镜头转头对照。逐个角度定位到毫秒，保存辅助骨修正与原动作两份结果。核对实际采样时间，多骨组合可从源重编，旧运行格式不变。
- [x] **L5 中，依赖 L4**。用命令行 `commands/render_qa/mod.rs`、工作台 `features/exporter/webVideoRecorder.ts` 和样例清单完成无叠图对照。固定其余输入，分别切换辅助骨、原色与动漫着色、轮廓和点密度。报告远眼遮挡、眼线发丝闪烁、往返跳变和各档成本，冻结验收指标及需要局部形变的区域。

**L 验收** — 标出哪些缺陷能靠辅助骨解决，哪些要补点、改渲染或留给 I。截图、视频与审核画面均无原画和标记。只把固定镜头样片记为视觉对照，自由视角留到 M 验收。

### G 保存动作并适配目标角色

- [x] **G1 中，依赖 F4**。扩展创作 `query/action.rs`、`query/action/poses.rs`、`tests/actions.rs`。写出带版本的动作模板，保留独立毫秒键、部件角色、左右侧、局部轴、具名二维姿势和接触意图。读取旧模板不丢语义，模板内无目标点下标。
- [x] **G2 中，依赖 G1**。在创作 `query/action.rs`、新增 `query/action/mapping.rs`、`tests/actions.rs`、`tests/poses.rs` 实现映射预览。覆盖改名、左右侧、相反轴、父链冲突、重复候选、比例变化和缺少姿势。列出跳过项、关节越界和不支持的通道，歧义未消除前禁止确认。
- [x] **G3 中，依赖 G2、E3**。在创作 `repository/transaction.rs`、`portable/session.rs`、编译器 `entity/document.rs`、命令行 `commands/entity/operations.rs` 和 `examples/authoring/inspector/transfer.mjs` 保存来源版本、映射与已展开的目标轨道，保留目标几何与部件限制。升级模板时产生差异候选，保留目标的局部编辑。

**G 验收** — 将改名的挥手动作应用到另一角色，复查两次接触与目标关节限位。断开模板后能重开播放。改动模板后原场景保持不变。目标匹配歧义时不能确认。

### H 修复快速动作采样，保留可编辑来源

- [x] **H1 中，无前置**。在编译器 `pipelines/mesh/anim.rs`、`pipelines/mesh/types.rs`、`tests/retarget_3d_anim.rs` 建立源求值基准和分骨骼时间选择。构造 1 秒内超过 40 个键、仅 247–253 毫秒抬手的样例，另测短促落脚、跳变、循环接缝和长父子链，先记录现有误差再固定允许误差和预算。
- [x] **H2 中，依赖 H1**。在编译器 `pipelines/mesh/anim.rs`、`pipelines/mesh/retarget.rs`、`pipelines/mesh/surfel/sample.rs`、`pipelines/mesh/showroom.rs`、`tests/retarget_3d_anim.rs` 让直接导入、动作重定向和表面采样都按最差误差补键，同分取最早时刻。导入报告给出误差峰值、部件、时刻与覆盖范围。对现有隐藏关节的零缩放保留播放行为，独立检查保持键的边界。超过预算时显式返回错误或列明不可满足的精度。

**H2 验收** — 比较原始时间与段内探针的角度和末端位置，包含 247–253 毫秒的短动作。重定向和表面导入在同一误差约定下分别验收。

- [x] **H3 中，依赖 H2、F4**。在编译器 `pipelines/mesh/glb.rs`、`pipelines/mesh/surfel/sample.rs`、`pipelines/mesh/types.rs`、`pipelines/mesh/showroom.rs` 可选记录源内容标识、节点、图元、三角形、重心坐标、骨权重与单位变换。检查重排后的点能回到原三角形，重复导入可识别拓扑变化。
- [x] **H4 中，依赖 H3**。在编译器 `entity/source.rs`、`pipelines/surface/mod.rs`、新增 `pipelines/mesh/authoring.rs`、命令行 `commands/bake_mesh.rs` 和编译器 `tests/author_surface.rs` 接通可表达的导入子集。刚性与可无损表达的父子混合绑定在修改关节、重开后保持一致。其余模型仍能走旧播放导入并返回不可编辑的原因。

**H 验收** — H1–H2 独立交付。H3–H4 再比对可编辑源重编译后的绑定、静止姿态和运动结果。多权重不能无声降为刚性。

### M 时间、宿主参数与视角共同驱动

- [x] **M1 中，依赖 L5、F4**。在编译器 `entity/tracks.rs`、新增 `entity/drivers.rs`、`pipelines/surface/rig.rs` 和 `tests/author_tracks.rs` 定义内存中的参数、样本、作用域和目标绑定。用一个转头角与一个微笑强度驱动不同骨骼。拒绝非法范围、未声明的叠加、重复角度、缺少参考骨和视角反向修改参考骨。
- [x] **M2 中，依赖 M1**。在模拟 `lib.rs`、`agent_rt.rs`、`packet.rs`、`skeleton.rs` 和协议 `index.ts` 接通角色参数覆盖与清除。对照默认、轨道、宿主值、显式零、广播和非法输入。当前实例暂停或切动作后保留覆盖，移除重建后清空。清除时回到当前轨道，两个角色互不串值。

**M2 检查点** — 同一资产放两个实例，分别转头和微笑。数值能改变真实姿态或共享表情，重复定位结果一致。旧的未绑定参数及旧动作播放行为保持不变。

- [x] **M3 中，依赖 M2**。在模拟 `camera.rs`、`skeleton.rs`、`lib.rs`、`preview.rs` 和新增 `view.rs` 分离角色推进与只读视图计算。按[相对视角规则](plan.md#62-m-每个逻辑帧推进一次每台相机独立计算)在头骨局部求角。验证 45° 插值、左右符号、非零父骨旋转、同转、正交平移、背面接缝和未覆盖角度。原有四向、八向与静态卡片选择保留。
- [x] **M4 中，依赖 M3、L3**。在渲染 `surfel_rt.rs`、`particle_emitter.rs`、跨端 `runtime/pose.rs`、模拟 `observation.rs` 与命令行 `commands/render_qa/mod.rs` 接入双镜头内存预览。共享逻辑帧号，隔离各视图的姿态缓存、位移对照和细节历史。比较正侧正与侧正侧两种查询次序，检查同帧事件和发射只消费一次，记录单、双视图开销。

**M4 检查点** — 暂停角色只转相机、固定相机只转头、头和镜头同转三种场景分别验收。正侧两台相机看到不同的脸型修正，动作、世界接触和挂点不变。禁用已烘焙的修正后再比对样片，避免重复叠加。

- [x] **M5 中，依赖 M4**。在编译器 `entity/document.rs`、`entity/source.rs`、`entity/product/incremental.rs`、格式新增 `v6/mod.rs` 和 `pack.rs` 接通按需版本化的驱动数据。区分源、分块、场景、包和能力版本。确认前重编，读端先行。旧源和无新特性产物标识稳定，错误版本、未知必需块、损坏索引及超预算输入明确失败。
- [x] **M6 中，依赖 M5**。在工作台 `features/timeline/ActorPosePanel.tsx`、`features/timeline/useActorInspection.ts`、`features/inspector/InspectorPanel.tsx`、网页 `VoxletStage.tsx` 和移动端 `index.tsx` 接入参数试调、清除及按视图检查。显示当前值来源、相邻角度、权重和实际时刻。选中校准角微调辅助骨，显式保存才生成修正草稿。缺少查询能力时明确提示，禁止展示旧值。
- [x] **M7 中，依赖 M6、E3**。贯通跨端 `targets/`、创作 `playback.rs`、`repository/evidence.rs`、工作台 `App.tsx` 与 `features/exporter/webVideoRecorder.ts`。保存并重放时间、参数和镜头输入，方向变体按显式映射核对。比较实时、跳转、视频逐帧、离线重开和恢复。目标端均能读取后开放仅骨骼驱动的导出。

**M 验收** — 同一资产在原生、网页及移动端按同一录制输入回放。核对指定视角下的姿态及画面，缺少桥接或实测的端单列待验证。无参考图也能播放，未声明的动作回退不能通过。此时即可交付骨骼驱动，无需等待 I、J。

### I 先证明少量点的形变可以重建

- [x] **I1 中，依赖 M1、L5**。在编译器 `pipelines/surface/mod.rs`、新增 `pipelines/surface/shapes.rs`、`entity/tracks.rs`、`tests/author_surface.rs` 以显式命名点制作眨眼与口形，在内存中共用时间、参数与视角权重映射，记录受影响点数和增量字节。点重排不改变目标，缺点、重名或基准不匹配时拒绝。
- [x] **I2 中，依赖 I1、M5**。在格式 `lib.rs`、`surfel.rs`、`v6/mod.rs`、`pack.rs` 和新增 `v6/tests.rs` 扩展形状表、稀疏偏移、权重轨道与独立能力声明。校验总解码量和每点影响数。检查损坏索引、重复偏移和超预算输入，旧版样例字节保持不变。
- [x] **I3 中，依赖 I2、M4**。在编译器 `pipelines/surface/rig.rs`、模拟 `observation.rs`、创作 `playback/particle.rs`、`scene/measure/particles.rs`、`query/region.rs` 统一先局部形变、再蒙皮、最后应用角色变换。世界查询排除相机修正，屏幕命中使用该视图。权重为零回到静止形状，两个非零目标组合后查询能命中正确位置。

**I 验收** — 以同一批源点在权重 0、0.5、1 和两个形状叠加时比较手算结果、解码坐标及射线命中。暂不开启公众导出。导入模型要支持这条路径时另依赖 H4。

### J 渲染和发布新能力

- [x] **J1 中，依赖 I3**。在渲染 `surfel_rt.rs`、`surfel_rt/sampling.rs`、`shaders/surfel.wgsl`、`shaders/surfel_pretransformed.wgsl`、`pipelines.rs` 接入按实例权重和各级点映射。在共用求值函数只加一次偏移。检查直接与预变换绘制一致，覆盖法向、切线、半径、包围盒外扩、关键点保留率和旧资产路径。
- [x] **J2 中，依赖 J1、M7**。在工作台 `features/inspector/InspectorPanel.tsx` 将选区偏移保存为形状候选，绑定参数或指定视角。通过渲染 `morph.rs`、创作 `guard/evaluate.rs`、跨端 `runtime/particles.rs` 和协议 `index.ts` 比较当前姿态、转场起点和跨端能力。指定视图、实例和表面，核对专用转场及通用路径在多角色独立眨眼、低细节、扩展骨索引时不会串点。仅在目标端支持时开放形变导出。
- [x] **J3 中，依赖 J2**。在编译器 `entity/tracks.rs`、格式 `v6/mod.rs`、模拟 `skeleton.rs`、创作 `scene/measure/particles.rs`、渲染 `surfel_rt.rs` 增加部件显隐及已定义材质的离散切换。使用保持键，隐藏本部件的视觉与拾取，保留子级、挂点和接触检查。验证非法材质、二维换图与独立版本能力。未贯通的表现继续禁用相应能力。

**J 验收** — 比较直接绘制与预变换的输出、跨版本读写、过渡、遮挡和资源开销。旧端打开新特性文件明确失败。仅使用骨骼驱动的包无需形变能力，未用新特性的包保持旧版本，旧资产无额外逐点缓冲区。

### N 人工智能辅助校准和人工确认

- [x] **N1 中，依赖 L3、L5**。在命令行 `commands/entity/review.rs`、创作 `query/region.rs`、`scene/measure/particles/region.rs`、`guard/readiness.rs` 和 `repository/evidence.rs` 增加原画偏差报告。绑定校准修订、镜头、动作、时刻、可见区域和点预算。统计轮廓重合、独立锚点偏差、遮挡与闪烁。用已知局部偏移核对方向和大小，未观测处标未知，无模型服务也能复算。
- [x] **N2 中，依赖 N1、M7、E3**。在命令行 `commands/entity/operations.rs`、`commands/mcp/entity.rs`、`commands/schema/authoring.rs`、创作 `guard/repair.rs` 和 `repository/transaction.rs` 提供受限提案。先用区域反查和局部试改生成骨骼或视角规则候选，附允许区域、基准版本、理由、预算和预期改善。拒绝锁定区、失效地址、改动参考图及过期草稿，保留原活动版本。

**N2 检查点** — 不接模型服务也能用相同命令生成与复核候选。让工具尝试修改未授权部件、覆盖旧修订或直接确认，均不能越过工程约束。保留模型调用和重试记录，原画默认留在工程内。

- [x] **N3 中，依赖 N2、J2**。在创作 `guard/evaluate.rs`、`portable/session.rs`、`tests/repository.rs`、`tests/session.rs` 和 `examples/authoring/` 的样例中接入稀疏形状候选。复查基础版与候选的校准角、独立留出角、动作、保护区和性能。复现一次改善后人工确认并恢复，再覆盖单角改善但邻角退化、无进展、预算用尽、缺证据和中断重试。

**N 验收** — 从误差区域追到稳定源地址，能解释具体变化和跨视角结果。需视觉审批的便携草稿回原生工程确认。失败、拒绝或重复提交不改变活动版本，恢复后可离线重建原画面与匹配证据。样例、检查结果与人工判定作为 P1 最终交付记录。

**P1 综合验收** — 在 H4 支持的模型上应用 G3 的挥手模板，接入 L 的校准资料，用 M、I、J 同时播放转头、眨眼和说话。分别验证可映射和缺失表情参数的目标角色。暂停后双视图观察，按 N 的报告试改一侧眼角，确认、离线重开并恢复。对照源、画面、接触和运行包，旧场景与另一角色不变。单项可提前交付，整期完成需 28 项和综合验收都有证据。

## 历史存储

### K 先测量，再决定是否共享编译块

- [ ] **K1 小，可与 A 并行**。扩展 `scripts/authoring/profile.mjs` 和 `docs/AUTHORING_CAPACITY.md`，用同一批输入记录 1、10、100 次纯动作编辑以及改几何对照，按方案第 7 节分项报告。测量后决定是否值得继续，注明比较基线与判定依据。
- [ ] **K2 中，依赖 K1 的收益结论、D3**。在编译器 `entity/product.rs`、格式 `v5/directory.rs`、创作 `repository/files.rs`、新增 `repository/blocks.rs`、`repository/mod.rs` 增加可选不可变块清单。保留原目录读取。先写块再发布清单，完全相同的几何块只写一次。
- [ ] **K3 中，依赖 K2**。在创作 `repository/transaction.rs`、`repository/evidence.rs`、`scene/archive.rs`、`tests/repository.rs`、`tests/session.rs` 覆盖缺块、损坏、发布中断、重试和旧目录恢复。导出后移走项目块目录，在独立位置复原并逐字节核对原文件。

**K 验收** — 公布整体存储净变化、确认耗时分布、失败与重试情况。逐版本比对源、场景、资产包、映射和检查结果。如收益不成立，保留基线报告与原布局。首版不清理历史数据。

## 验证范围

A–F 的结果见 [P0 验收记录](p0-acceptance.md)。下表是复测入口和后续实施时的验证建议。P1 已完成本轮编译、测试、工作台和综合回归，逐项结果及验证边界见 [P1 验收记录](p1-acceptance.md)。P2 尚未执行。

| 范围 | 建议验证 |
| --- | --- |
| A–B | `cargo test -p voxlet-sim`、`cargo test -p voxlet-ffi`、双角色工作台定位和二维逐帧检查 |
| C–F | `cargo test -p voxlet-compiler --test author_tracks --test author_joint --test author_pixels --test author_surface --test source_blocks`、`cargo test -p voxlet-authoring`、`cargo test -p voxlet-cli`、新旧文档往返、网页及移动端会话导出重开 |
| L | 工作台原画开关、锚点锁定、窗口缩放、跨角色切换、缺图重联、导出重开。对照固定镜头样片、关闭叠图视频及各细节档 |
| G–H | `cargo test -p voxlet-authoring --test actions --test poses`、`cargo test -p voxlet-compiler --test retarget_3d_anim --test author_surface`、动作迁移示例、短动作与不可编辑绑定样例 |
| M | `cargo test -p voxlet-sim`、`cargo test -p voxlet-ffi`、`cargo test -p voxlet-format`、`cargo test -p voxlet-authoring --test playback --test session`。核对协议、双相机逆序、事件计数、工作台录制、各端播放和能力拒绝 |
| I–J | `cargo test -p voxlet-format`、`cargo test -p voxlet-gpu`、`cargo test -p voxlet-authoring --test probe_region`。手算形变、采样、预变换、转场与拾取对照，记录峰值显存、帧耗时及包体积 |
| N | `cargo test -p voxlet-authoring --test goals --test repository --test session`、`cargo test -p voxlet-cli`、`scripts/authoring/coverage.mjs`。对照误差报告、保护区、失败重试、拒绝、确认和历史恢复 |
| 样例与场景交付 | `voxlet check` 返回成功并人工审阅 `voxlet render-qa` 实际渲染结果。保存输入版本、命令、原始画面和[第 8 节](plan.md#8-p1-验收发布与回退)的比较记录 |
| K | 容量脚本对照、故障恢复与独立导出 |
| 发布前 | 经授权后执行 `pnpm run check`，按目标端做开发构建并复核对应验收点。测试成功与视觉审批分别记录 |
