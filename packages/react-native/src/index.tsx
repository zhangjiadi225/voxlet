import React, { useMemo } from 'react';
import { requireNativeViewManager } from 'expo-modules-core';
import type { StyleProp, ViewStyle } from 'react-native';
import {
  decodeVoxletEvents,
  encodeVoxletPacket,
  type VoxletEngineEvent,
  type VoxletHostPacket,
} from '@voxlet/protocol';

export * from '@voxlet/protocol';

interface NativeVoxletViewProps {
  bundleUri: string;
  packet?: string;
  packets?: string[];
  transparent?: boolean;
  paused?: boolean;
  interactive?: boolean;
  onEvent?: (ev: { nativeEvent: { data: string } }) => void;
  onFailure?: (ev: { nativeEvent: { message: string } }) => void;
  style?: StyleProp<ViewStyle>;
}

let cachedNativeView: React.ComponentType<NativeVoxletViewProps> | null = null;

function resolveNativeView(): React.ComponentType<NativeVoxletViewProps> | null {
  if (cachedNativeView) return cachedNativeView;
  try {
    cachedNativeView = requireNativeViewManager<NativeVoxletViewProps>('VoxletReactNative');
    return cachedNativeView;
  } catch {
    return null;
  }
}

export interface VoxletViewProps {
  /** Local file URI (`file:///.../scene.vxc`), bundle asset name (`qingming-rainbow-bridge`), or absolute path. */
  bundleUri: string;
  /** Latest declarative command packet dispatched to the native Rust wgpu renderer. */
  packet?: VoxletHostPacket | string;
  /** Ordered batch of declarative command packets dispatched to the native Rust wgpu renderer. */
  packets?: Array<VoxletHostPacket | string>;
  /** Render with a transparent background so the character overlays host UI cleanly. */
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
export const VoxletView: React.FC<VoxletViewProps> = ({
  bundleUri,
  packet,
  packets,
  transparent = false,
  paused = false,
  interactive = true,
  onEvents,
  onFailure,
  fallback = null,
  style,
}) => {
  const NativeComponent = resolveNativeView();
  const serializedPacket = useMemo(() => {
    if (!packet) return undefined;
    return typeof packet === 'string' ? packet : encodeVoxletPacket(packet);
  }, [packet]);
  const serializedPackets = useMemo(() => {
    if (!packets || packets.length === 0) return undefined;
    return packets.map((p) => (typeof p === 'string' ? p : encodeVoxletPacket(p)));
  }, [packets]);

  if (!NativeComponent) {
    return <>{fallback}</>;
  }

  return (
    <NativeComponent
      bundleUri={bundleUri}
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
};
