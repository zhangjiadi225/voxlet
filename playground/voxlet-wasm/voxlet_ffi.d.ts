/* tslint:disable */
/* eslint-disable */

/**
 * Take the binary files individually and free the handle to discard unused files.
 */
export class WasmAuthoringOutput {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    paths(): string[];
    takeFile(path: string): Uint8Array | undefined;
    readonly resultJson: string;
}

/**
 * A reusable compiler context. Freeing it drops the upload, active version
 * and draft. No state is kept in a global table on Web.
 */
export class WasmAuthoringSession {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    execute(request_json: string): WasmAuthoringOutput;
}

export class WasmVoxletCompositor {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    capture(id: number, canvas: HTMLCanvasElement): void;
    static createOnCanvas(canvas: HTMLCanvasElement): Promise<WasmVoxletCompositor>;
    draw(width: number, height: number, quads: Float32Array | number[]): boolean;
    remove(id: number): void;
    uploadGrid(id: number, width: number, height: number, data: Uint8Array | number[]): void;
}

export class WasmVoxletEngine {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    advanceSession(dt_ms: number): string;
    checkEffectCommand(json: string): void;
    /**
     * Inspect and validate scene bindings without replacing a visible canvas.
     */
    static createHeadless(): WasmVoxletEngine;
    static createOnCanvas(canvas: HTMLCanvasElement, pixel_upscale: number): Promise<WasmVoxletEngine>;
    getActorJointsJson(actor_id: string): string | undefined;
    getActorOverridesJson(): string;
    getActorPoseForViewJson(actor_id: string, surface_id: string, view_json: string): string;
    getActorPoseJson(actor_id: string, surface_id: string): string;
    getFrameParticlesJson(frame_index: number): string;
    getFrameRgba(frame_index: number): Uint8Array;
    getInspectionMetaJson(): string;
    getLayerFrameRgba(actor: string, part: string, frame: number): Uint8Array;
    getLiveLayersJson(actor_id: string): string;
    getPerformanceJson(): string;
    getPlaybackTelemetryJson(): string;
    getRuntimeCapabilitiesJson(): string;
    getSpeechBubblesJson(): string;
    inspectJson(request_json: string): string;
    loadEmptyStage(): void;
    loadVxc(bytes: Uint8Array | number[]): void;
    morphToVxc(bytes: Uint8Array | number[], duration_ms: number, style: number): void;
    pickActorAt(ndc_x: number, ndc_y: number, aspect: number): string | undefined;
    pickLiveLayerAtJson(ndc_x: number, ndc_y: number): string;
    pickNonLayeredActorAt(ndc_x: number, ndc_y: number, aspect: number): string | undefined;
    previewObserved(dt_ms: number): string;
    resetPoseComparison(): void;
    resize(width: number, height: number): void;
    sendEffectCommand(json: string): void;
    sendPacket(json_packet: string): void;
    sessionRevision(): number;
    setCardUvProjection(card_id: string, coefficients: Float32Array | number[]): void;
    setInspectActor(actor_id: string): void;
    setLayerOverrideJson(actor_id: string, part: string, edit_json: string): void;
    setPixelUpscale(upscale: number): void;
    /**
     * Match the CLI's raw shading mode on this canvas, including replayed frames.
     */
    setRawSurfelColor(enabled: boolean): void;
    /**
     * Pin sampling detail and budget across frames. Omit both to resume automatic selection.
     */
    setSurfelSampling(detail?: string | null, budget?: number | null): void;
    setViewEffects(instances: Float32Array | number[]): void;
    stepAndRender(dt_ms: number): string | undefined;
    stepDeterministic(dt_ms: number): string;
    stepObserved(dt_ms: number, compose?: Function | null): string;
}

/**
 * Does not require a canvas, GPU, file access or a running engine.
 */
export function authorEntity(request_json: string): WasmAuthoringOutput;

export function convertImageToVxc(image_bytes: Uint8Array | number[], config_json: string): Uint8Array;

export function convertMeshToSurfelVxc(glb_bytes: Uint8Array | number[], id: string, resolution: number, outline_enabled: boolean, retarget_presets?: boolean | null): Uint8Array;

export function convertMeshToVxc(glb_bytes: Uint8Array | number[], id: string, resolution: number): Uint8Array;

export function craftPixelToVxc(recipe_json: string): Uint8Array;

export function createAuthoringSession(): WasmAuthoringSession;

/**
 * Compiler-enabled builds and their scene composer share the workspace release.
 */
export function sceneCompilerVersion(): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmauthoringoutput_free: (a: number, b: number) => void;
    readonly __wbg_wasmauthoringsession_free: (a: number, b: number) => void;
    readonly __wbg_wasmvoxletcompositor_free: (a: number, b: number) => void;
    readonly __wbg_wasmvoxletengine_free: (a: number, b: number) => void;
    readonly authorEntity: (a: number, b: number) => [number, number, number];
    readonly convertImageToVxc: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly convertMeshToSurfelVxc: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number, number, number];
    readonly convertMeshToVxc: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly craftPixelToVxc: (a: number, b: number) => [number, number, number, number];
    readonly createAuthoringSession: () => number;
    readonly sceneCompilerVersion: () => [number, number];
    readonly wasmauthoringoutput_paths: (a: number) => [number, number];
    readonly wasmauthoringoutput_resultJson: (a: number) => [number, number];
    readonly wasmauthoringoutput_takeFile: (a: number, b: number, c: number) => [number, number];
    readonly wasmauthoringsession_execute: (a: number, b: number, c: number) => [number, number, number];
    readonly wasmvoxletcompositor_capture: (a: number, b: number, c: any) => [number, number];
    readonly wasmvoxletcompositor_createOnCanvas: (a: any) => any;
    readonly wasmvoxletcompositor_draw: (a: number, b: number, c: number, d: number, e: number) => [number, number, number];
    readonly wasmvoxletcompositor_remove: (a: number, b: number) => void;
    readonly wasmvoxletcompositor_uploadGrid: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number];
    readonly wasmvoxletengine_advanceSession: (a: number, b: number) => [number, number, number, number];
    readonly wasmvoxletengine_checkEffectCommand: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_createHeadless: () => number;
    readonly wasmvoxletengine_createOnCanvas: (a: any, b: number) => any;
    readonly wasmvoxletengine_getActorJointsJson: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_getActorOverridesJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getActorPoseForViewJson: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly wasmvoxletengine_getActorPoseJson: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly wasmvoxletengine_getFrameParticlesJson: (a: number, b: number) => [number, number];
    readonly wasmvoxletengine_getFrameRgba: (a: number, b: number) => [number, number];
    readonly wasmvoxletengine_getInspectionMetaJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getLayerFrameRgba: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number];
    readonly wasmvoxletengine_getLiveLayersJson: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_getPerformanceJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getPlaybackTelemetryJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getRuntimeCapabilitiesJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getSpeechBubblesJson: (a: number) => [number, number];
    readonly wasmvoxletengine_inspectJson: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_loadEmptyStage: (a: number) => [number, number];
    readonly wasmvoxletengine_loadVxc: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_morphToVxc: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly wasmvoxletengine_pickActorAt: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasmvoxletengine_pickLiveLayerAtJson: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_pickNonLayeredActorAt: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasmvoxletengine_previewObserved: (a: number, b: number) => [number, number, number, number];
    readonly wasmvoxletengine_resetPoseComparison: (a: number) => void;
    readonly wasmvoxletengine_resize: (a: number, b: number, c: number) => void;
    readonly wasmvoxletengine_sendEffectCommand: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_sendPacket: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_sessionRevision: (a: number) => number;
    readonly wasmvoxletengine_setCardUvProjection: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly wasmvoxletengine_setInspectActor: (a: number, b: number, c: number) => void;
    readonly wasmvoxletengine_setLayerOverrideJson: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly wasmvoxletengine_setPixelUpscale: (a: number, b: number) => void;
    readonly wasmvoxletengine_setRawSurfelColor: (a: number, b: number) => void;
    readonly wasmvoxletengine_setSurfelSampling: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasmvoxletengine_setViewEffects: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_stepAndRender: (a: number, b: number) => [number, number, number, number];
    readonly wasmvoxletengine_stepDeterministic: (a: number, b: number) => [number, number, number, number];
    readonly wasmvoxletengine_stepObserved: (a: number, b: number, c: number) => [number, number, number, number];
    readonly wasm_bindgen_3a89e5ad36bddfaf___convert__closures_____invoke___js_sys_fb73700cc79ccb66___Function_fn_wasm_bindgen_3a89e5ad36bddfaf___JsValue_____wasm_bindgen_3a89e5ad36bddfaf___sys__Undefined___js_sys_fb73700cc79ccb66___Function_fn_wasm_bindgen_3a89e5ad36bddfaf___JsValue_____wasm_bindgen_3a89e5ad36bddfaf___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_3a89e5ad36bddfaf___convert__closures_____invoke___wasm_bindgen_3a89e5ad36bddfaf___JsValue__core_6a51abefd5362b2___result__Result_____wasm_bindgen_3a89e5ad36bddfaf___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3a89e5ad36bddfaf___convert__closures_____invoke___wasm_bindgen_3a89e5ad36bddfaf___sys__JsNullable_wgpu_28cfc03525c85c8___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_6a51abefd5362b2___result__Result_____wasm_bindgen_3a89e5ad36bddfaf___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3a89e5ad36bddfaf___convert__closures_____invoke___wasm_bindgen_3a89e5ad36bddfaf___sys__JsNullable_wgpu_28cfc03525c85c8___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_6a51abefd5362b2___result__Result_____wasm_bindgen_3a89e5ad36bddfaf___JsError___true__60: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3a89e5ad36bddfaf___convert__closures_____invoke___wasm_bindgen_3a89e5ad36bddfaf___sys__JsNullable_wgpu_28cfc03525c85c8___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_6a51abefd5362b2___result__Result_____wasm_bindgen_3a89e5ad36bddfaf___JsError___true__61: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_3a89e5ad36bddfaf___convert__closures_____invoke___wgpu_28cfc03525c85c8___backend__webgpu__webgpu_sys__gen_GpuDeviceLostInfo__GpuDeviceLostInfo______true_: (a: number, b: number, c: any) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
