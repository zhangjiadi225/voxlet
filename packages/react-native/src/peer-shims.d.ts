declare module 'expo' {
  import type React from 'react';
  export function requireNativeView<P = Record<string, unknown>>(
    moduleName: string,
    viewName?: string
  ): React.ComponentType<P>;
  export function requireOptionalNativeModule<T = Record<string, unknown>>(
    moduleName: string
  ): T | null;
}

declare module 'react-native' {
  export type ViewStyle = Record<string, unknown>;
  export type StyleProp<T> = T | T[] | null | undefined | false;
}
