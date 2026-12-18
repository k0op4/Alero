# Builds the Rust engine (../../rust) with cargokit and links it into the pb_bridge framework, which is where
# flutter_rust_bridge looks for it on iOS. Run by `flutter build ios`; needs Xcode and `rustup target add aarch64-apple-ios`.
Pod::Spec.new do |s|
  s.name             = 'pb_bridge'
  s.version          = '0.0.1'
  s.summary          = 'Alero engine (Rust) for Flutter.'
  s.description      = 'The protocol, pairing and transfer engine of Alero, built with cargokit.'
  s.homepage         = 'https://github.com/k0op4/Alero'
  s.license          = { :type => 'GPL-3.0-or-later' }
  s.author           = { 'Alero' => 'noreply@github.com' }
  s.source           = { :path => '.' }
  s.source_files     = 'Classes/**/*'
  s.dependency 'Flutter'
  s.platform = :ios, '15.0'
  s.swift_version = '5.0'

  s.script_phase = {
    :name => 'Build Rust library',
    :script => 'sh "$PODS_TARGET_SRCROOT/../cargokit/build_pod.sh" ../../rust pb_bridge',
    :execution_position => :before_compile,
    :input_files => ['${BUILT_PRODUCTS_DIR}/cargokit_phony'],
    :output_files => ['${BUILT_PRODUCTS_DIR}/libpb_bridge.a'],
  }
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
    'EXCLUDED_ARCHS[sdk=iphonesimulator*]' => 'i386',
    'OTHER_LDFLAGS' => '-force_load ${BUILT_PRODUCTS_DIR}/libpb_bridge.a',
  }
end
