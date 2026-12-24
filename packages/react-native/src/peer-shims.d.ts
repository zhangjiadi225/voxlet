declare module 'expo-modules-core' {
  import type React from 'react';
  export function requireNativeViewManager<P = Record<string, unknown>>(
    viewName: string
  ): React.ComponentType<P>;
}

declare module 'react-native' {
  export type ViewStyle = Record<string, unknown>;
  export type StyleProp<T> = T | T[] | null | undefined | false;
}
