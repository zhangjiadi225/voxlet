import { requireOptionalNativeModule } from 'expo';
import { readCapabilities } from './runtime.js';
import type { VoxletRuntimeCapabilities } from '@voxlet/protocol';

interface NativeVoxletModule {
  isNativeLibraryLoaded?: boolean;
  runtimeCapabilitiesJson?: string;
  compileExec?(requestJson: string): Promise<string>;
}

let cachedModule: NativeVoxletModule | null | undefined;

export function getNativeModule(): NativeVoxletModule | null {
  if (cachedModule !== undefined) return cachedModule;
  try {
    cachedModule = requireOptionalNativeModule<NativeVoxletModule>('VoxletReactNative');
  } catch {
    cachedModule = null;
  }
  return cachedModule;
}

/** Query the installed binary before loading an asset. Missing capabilities are unavailable. */
export function getRuntimeCapabilities(): VoxletRuntimeCapabilities {
  const mod = getNativeModule();
  return readCapabilities(mod?.isNativeLibraryLoaded === false ? undefined : mod?.runtimeCapabilitiesJson);
}

/**
 * Returns true when both the Expo module AND the Rust native binary are loaded on this device
 * (false in Expo Go or unsupported 32-bit Android ABIs so hosts can cleanly fall back to static posters).
 */
export function isVoxletNativeAvailable(): boolean {
  const mod = getNativeModule();
  if (!mod) return false;
  return mod.isNativeLibraryLoaded !== false;
}
