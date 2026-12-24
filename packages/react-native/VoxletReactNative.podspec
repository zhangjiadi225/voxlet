Pod::Spec.new do |s|
  s.name           = 'VoxletReactNative'
  s.version        = '0.2.0'
  s.summary        = 'Embedded Rust + wgpu GPU pixel world renderer for React Native / Expo'
  s.description    = 'NSH-style embedded CAMetalLayer wgpu view driving .vxc pixel worlds with zero JS bridge overhead'
  s.author         = 'Voxlet'
  s.homepage       = 'https://github.com/zhangjiadi225/voxlet'
  s.platforms      = { :ios => '17.0' }
  s.source         = { git: '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'
  s.source_files = 'ios/**/*.swift'
  s.preserve_paths = '.cache/ios/**/*'
  s.vendored_frameworks = '.cache/ios/VoxletKit.{framework,xcframework}'
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES'
  }
end
