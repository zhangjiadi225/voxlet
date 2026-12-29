import React, { useMemo } from 'react';
import { requireNativeView } from 'expo';
import type { StyleProp, ViewStyle } from 'react-native';
import {
  decodeVoxletEvents,
  encodeVoxletPacket,
  type VoxletEngineEvent,
  type VoxletHostPacket,
} from '@voxlet/protocol';

import { getRuntimeCapabilities, isVoxletNativeAvailable } from './native.js';
import { createViewHandle, type NativeInspectionView, type VoxletViewHandle } from './runtime.js';

export type { VoxletEngineEvent, VoxletHostPacket } from '@voxlet/protocol';
export { getRuntimeCapabilities, isVoxletNativeAvailable } from './native.js';
export type { VoxletViewHandle } from './runtime.js';

interface NativeVoxletViewProps {
  ref?: React.Ref<NativeInspectionView>;
  bundleUri: string;
  reloadKey?: string;
  pixelUpscale?: number;
  packet?: string;
  packets?: string[];
  transparent?: boolean;
  paused?: boolean;
  interactive?: boolean;
  onEvent?: (ev: { nativeEvent: { data: string } }) => void;
  onFailure?: (ev: { nativeEvent: { message: string } }) => void;
  style?: StyleProp<ViewStyle>;
}

let cachedNativeView: React.ComponentType<NativeVoxletViewProps> | null | undefined;

function resolveNativeView(): React.ComponentType<NativeVoxletViewProps> | null {
  if (cachedNativeView !== undefined) return cachedNativeView;
  try {
    cachedNativeView = requireNativeView<NativeVoxletViewProps>('VoxletReactNative');
  } catch {
    cachedNativeView = null;
  }
  return cachedNativeView;
}

export interface VoxletViewProps {
  /** Local file URI (`file:///.../scene.vxc`), bundle asset name (`qingming-rainbow-bridge`), or absolute path. */
  bundleUri: string;
  /** Change this value to force reloading when a `.vxc` file is overwritten in place (e.g. live avatar edits). */
  reloadKey?: string | number;
  /** Integer virtual-pixel upscale factor (`1..8`, default `2`). */
  pixelUpscale?: number;
  /** Latest declarative command packet dispatched to the native Rust wgpu renderer. */
  packet?: VoxletHostPacket | string;
  /** Ordered batch of declarative command packets dispatched to the native Rust wgpu renderer. */
  packets?: Array<VoxletHostPacket | string>;
  /** Render with a transparent background so the character/avatar overlays host UI cleanly. */
  transparent?: boolean;
  paused?: boolean;
  interactive?: boolean;
  onEvents?: (events: VoxletEngineEvent[]) => void;
  onFailure?: (message: string) => void;
  fallback?: React.ReactNode;
  style?: StyleProp<ViewStyle>;
}

/**
 * Embedded GPU pixel/voxel view for React Native / Expo.
 * Mounts `VoxletAppView` (`CAMetalLayer`, CADisplayLink) on iOS and `VoxletView` (`TextureView` + Vulkan/GLES, Choreographer) on Android.
 */
export const VoxletView = React.forwardRef<VoxletViewHandle, VoxletViewProps>(function VoxletView({
  bundleUri,
  reloadKey,
  pixelUpscale = 2,
  packet,
  packets,
  transparent = false,
  paused = false,
  interactive = true,
  onEvents,
  onFailure,
  fallback = null,
  style,
}, ref) {
  const NativeComponent = resolveNativeView();
  const serializedPacket = useMemo(() => {
    if (!packet) return undefined;
    return typeof packet === 'string' ? packet : encodeVoxletPacket(packet);
  }, [packet]);
  const serializedPackets = useMemo(() => {
    if (!packets || packets.length === 0) return undefined;
    return packets.map((p) => (typeof p === 'string' ? p : encodeVoxletPacket(p)));
  }, [packets]);
  const serializedReloadKey = reloadKey !== undefined ? String(reloadKey) : '';
  // A different ref object detaches old requests even if React reuses the native view.
  const selection = useMemo(() => React.createRef<NativeInspectionView>(), [bundleUri, serializedReloadKey]);
  React.useImperativeHandle(ref, () => createViewHandle(selection, bundleUri, serializedReloadKey,
    NativeComponent ? getRuntimeCapabilities() : { liveLayerPicking: false }),
    [selection, bundleUri, serializedReloadKey, NativeComponent]);

  if (!NativeComponent || !isVoxletNativeAvailable()) {
    return <>{fallback}</>;
  }

  return (
    <NativeComponent
      ref={selection}
      bundleUri={bundleUri}
      reloadKey={serializedReloadKey}
      pixelUpscale={pixelUpscale}
      packet={serializedPacket}
      packets={serializedPackets}
      transparent={transparent}
      paused={paused}
      interactive={interactive}
      style={style}
      onEvent={(e) => {
        if (onEvents && e.nativeEvent?.data) {
          const decoded = decodeVoxletEvents(e.nativeEvent.data);
          if (decoded.length > 0) onEvents(decoded);
        }
      }}
      onFailure={(e) => {
        onFailure?.(e.nativeEvent?.message ?? 'Voxlet native renderer error');
      }}
    />
  );
});
