require 'fileutils'
require 'json'
require 'open3'

# Keep the vendored framework inside the pod's file set without copying both
# slices for every installation. A failed fetch must stop pod installation.
root, status = Open3.capture2('node', 'prepare-native.cjs', 'ios', chdir: __dir__)
raise 'Could not prepare the Voxlet iOS framework' unless status.success?
link = File.join(__dir__, '.cache', 'native-ios')
FileUtils.mkdir_p(File.dirname(link))
if File.symlink?(link) && File.readlink(link) != root.strip
  File.unlink(link)
end
File.symlink(root.strip, link) unless File.symlink?(link)

Pod::Spec.new do |s|
  s.name           = 'VoxletReactNative'
  s.version        = JSON.parse(File.read(File.join(__dir__, 'package.json')))['version']
  s.summary        = 'Embedded Rust + wgpu GPU pixel world renderer for React Native / Expo'
  s.description    = 'NSH-style embedded CAMetalLayer wgpu view driving .vxc pixel worlds with zero JS bridge overhead'
  s.license        = { :type => 'MIT', :file => 'LICENSE' }
  s.author         = 'Voxlet'
  s.homepage       = 'https://github.com/zhangjiadi225/voxlet'
  s.platforms      = { :ios => '17.0' }
  s.source         = { git: '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'
  s.source_files = 'ios/**/*.swift'
  s.preserve_paths = '.cache/native-ios/**/*'
  s.vendored_frameworks = '.cache/native-ios/VoxletKit.xcframework'
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES'
  }
end
