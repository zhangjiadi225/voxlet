require 'fileutils'
require 'json'
require 'open3'

def sync_prebuilt_ios_framework(pod_root)
  stdout, status = Open3.capture2(
    'node',
    '-e',
    "const p=require.resolve('@voxlet/native-ios/package.json',{paths:[process.cwd()]});console.log(p);",
    chdir: pod_root
  )
  return unless status.success?

  pkg_json_path = stdout.strip
  return if pkg_json_path.empty? || !File.exist?(pkg_json_path)

  pkg_dir = File.dirname(pkg_json_path)
  src_xcf = File.join(pkg_dir, 'prebuilt', 'VoxletKit.xcframework')
  return unless File.directory?(src_xcf)

  pkg_version = JSON.parse(File.read(pkg_json_path))['version'].to_s
  cache_dir = File.join(pod_root, '.cache', 'ios')
  dst_xcf = File.join(cache_dir, 'VoxletKit.xcframework')
  stamp_file = File.join(cache_dir, '.source')
  expected_stamp = "#{pkg_version}:#{src_xcf}"

  return if File.directory?(dst_xcf) && File.exist?(stamp_file) && File.read(stamp_file).strip == expected_stamp

  FileUtils.mkdir_p(cache_dir)
  FileUtils.rm_rf(dst_xcf)
  FileUtils.cp_r(src_xcf, dst_xcf)
  File.write(stamp_file, expected_stamp)
rescue StandardError
  # Fall back to pre-staged .cache/ios or expo config-plugin artifact when @voxlet/native-ios is unavailable.
end

sync_prebuilt_ios_framework(__dir__)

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
  s.preserve_paths = '.cache/ios/**/*'
  s.vendored_frameworks = '.cache/ios/VoxletKit.{framework,xcframework}'
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES'
  }
end
