/* tslint:disable */
/* eslint-disable */

export class WasmVoxletEngine {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    static createOnCanvas(canvas: HTMLCanvasElement, pixel_upscale: number): Promise<WasmVoxletEngine>;
    getFrameParticlesJson(frame_index: number): string;
    getFrameRgba(frame_index: number): Uint8Array;
    getInspectionMetaJson(): string;
    getPlaybackTelemetryJson(): string;
    getSpeechBubblesJson(): string;
    loadVxc(bytes: Uint8Array | number[]): void;
    morphToVxc(bytes: Uint8Array | number[], duration_ms: number, style: number): void;
    pickActorAt(ndc_x: number, ndc_y: number, aspect: number): string | undefined;
    resize(width: number, height: number): void;
    sendPacket(json_packet: string): void;
    setInspectActor(actor_id: string): void;
    setPixelUpscale(upscale: number): void;
    stepAndRender(dt_ms: number): string | undefined;
    stepDeterministic(dt_ms: number): string;
}

export function convertImageToVxc(image_bytes: Uint8Array | number[], config_json: string): Uint8Array;

export function convertMeshToSurfelVxc(glb_bytes: Uint8Array | number[], id: string, resolution: number, outline_enabled: boolean): Uint8Array;

export function convertMeshToVxc(glb_bytes: Uint8Array | number[], id: string, resolution: number): Uint8Array;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmvoxletengine_free: (a: number, b: number) => void;
    readonly convertImageToVxc: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly convertMeshToSurfelVxc: (a: number, b: number, c: number, d: number, e: number, f: number) => [number, number, number, number];
    readonly convertMeshToVxc: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly voxlet_runtime_create: (a: number, b: number) => number;
    readonly voxlet_runtime_destroy: (a: number) => void;
    readonly voxlet_runtime_load_vxc: (a: number, b: number, c: number) => number;
    readonly voxlet_runtime_morph_to_vxc: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly voxlet_runtime_poll_events: (a: number, b: number, c: number) => number;
    readonly voxlet_runtime_resize: (a: number, b: number, c: number) => void;
    readonly voxlet_runtime_send_packet: (a: number, b: number) => number;
    readonly voxlet_runtime_step_and_render: (a: number, b: number) => number;
    readonly wasmvoxletengine_createOnCanvas: (a: any, b: number) => any;
    readonly wasmvoxletengine_getFrameParticlesJson: (a: number, b: number) => [number, number];
    readonly wasmvoxletengine_getFrameRgba: (a: number, b: number) => [number, number];
    readonly wasmvoxletengine_getInspectionMetaJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getPlaybackTelemetryJson: (a: number) => [number, number];
    readonly wasmvoxletengine_getSpeechBubblesJson: (a: number) => [number, number];
    readonly wasmvoxletengine_loadVxc: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_morphToVxc: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly wasmvoxletengine_pickActorAt: (a: number, b: number, c: number, d: number) => [number, number];
    readonly wasmvoxletengine_resize: (a: number, b: number, c: number) => void;
    readonly wasmvoxletengine_sendPacket: (a: number, b: number, c: number) => [number, number];
    readonly wasmvoxletengine_setInspectActor: (a: number, b: number, c: number) => void;
    readonly wasmvoxletengine_setPixelUpscale: (a: number, b: number) => void;
    readonly wasmvoxletengine_stepAndRender: (a: number, b: number) => [number, number, number, number];
    readonly wasmvoxletengine_stepDeterministic: (a: number, b: number) => [number, number, number, number];
    readonly wasm_bindgen_ebeed6771fa8826e___convert__closures_____invoke___js_sys_e6c6e47914942663___Function_fn_wasm_bindgen_ebeed6771fa8826e___JsValue_____wasm_bindgen_ebeed6771fa8826e___sys__Undefined___js_sys_e6c6e47914942663___Function_fn_wasm_bindgen_ebeed6771fa8826e___JsValue_____wasm_bindgen_ebeed6771fa8826e___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_ebeed6771fa8826e___convert__closures_____invoke___wasm_bindgen_ebeed6771fa8826e___JsValue__core_6a51abefd5362b2___result__Result_____wasm_bindgen_ebeed6771fa8826e___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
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
