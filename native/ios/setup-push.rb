# Run after `cargo tauri ios init`. Edit only the generated project; keep
# Tauri's Rust build phase, assets, workspace and host scheme intact.
require 'xcodeproj'

team = ENV.fetch('APPLE_DEVELOPMENT_TEAM')
environment = ARGV.first
unless ARGV.length == 1 && %w[development production].include?(environment) && !team.empty?
  abort 'Usage: APPLE_DEVELOPMENT_TEAM=<team> ruby ios/setup-push.rb development|production'
end

Dir.chdir(File.expand_path('../gen/apple', __dir__))
project = Xcodeproj::Project.open('croffle-native.xcodeproj')
host = project.targets.find { |target| target.name == 'croffle-native_iOS' }
abort 'Run cargo tauri ios init first' unless host

bundle = 'app.croffle.client'
name = 'NotificationService'
group = "$(AppIdentifierPrefix)#{bundle}.notifications"
info_path = "#{host.name}/Info.plist"
info = Xcodeproj::Plist.read_from_path(info_path)
info['CrofflePreviewKeychainGroup'] = group
Xcodeproj::Plist.write_to_path(info, info_path)

# Keep the original default group first: pairing and revocation credentials
# are private to the app. Only the second group is shared with the extension.
path = "#{host.name}/#{host.name}.entitlements"
entitlements = Xcodeproj::Plist.read_from_path(path)
entitlements['aps-environment'] = environment
entitlements['keychain-access-groups'] = ["$(AppIdentifierPrefix)#{bundle}", group]
Xcodeproj::Plist.write_to_path(entitlements, path)
service_path = "#{name}.entitlements"
Xcodeproj::Plist.write_to_path({ 'keychain-access-groups' => [group] }, service_path)

service = project.targets.find { |target| target.name == name }
unless service
  service = project.new_target(:app_extension, name, :ios, host.deployment_target, project.products_group, :swift)
  # xcodeproj's implicit Foundation reference is pinned to the gem's SDK
  # version, not the one installed. Swift auto-links from the active SDK.
  service.frameworks_build_phase.files.dup.each(&:remove_from_project)
  sources = project.new_group(name)
  %w[../../notification-service/NotificationService.swift ../../ios/Sources/PreviewCrypto.swift].each do |source|
    service.source_build_phase.add_file_reference(sources.new_file(source))
  end
  host.add_dependency(service)
  embed = host.new_copy_files_build_phase('Embed App Extensions')
  embed.dst_subfolder_spec = '13' # PlugIns
  embed.add_file_reference(service.product_reference).settings = { 'ATTRIBUTES' => ['RemoveHeadersOnCopy'] }
end

# Tauri generates no privacy manifest. App Store Connect needs one at the
# root of the app, so add it to projects set up before it existed too.
manifest = '../../ios/PrivacyInfo.xcprivacy'
privacy = project.files.find { |file| file.path == manifest } || project.new_file(manifest)
privacy.last_known_file_type = 'text.xml'
host.resources_build_phase.add_file_reference(privacy, true)

# The Korean permission texts of Info.plist, which Tauri does not copy.
strings = '../../ko.lproj/InfoPlist.strings'
unless project.files.any? { |file| file.path == strings }
  texts = project.main_group.new_variant_group('InfoPlist.strings')
  texts.new_file(strings).name = 'ko'
  host.resources_build_phase.add_file_reference(texts)
  project.root_object.known_regions |= ['ko']
end

host.build_configurations.each do |config|
  config.build_settings['DEVELOPMENT_TEAM'] = team
end
# xcodeproj adds Debug and Release even if XcodeGen used lower-case names.
configs = host.build_configurations.map(&:name)
service.build_configurations.dup.each do |config|
  unless configs.include?(config.name)
    config.remove_from_project
    next
  end
  config.build_settings.merge!(
    'PRODUCT_NAME' => name,
    'PRODUCT_BUNDLE_IDENTIFIER' => "#{bundle}.#{name}",
    'DEVELOPMENT_TEAM' => team,
    'CODE_SIGN_STYLE' => 'Automatic',
    'CODE_SIGN_ENTITLEMENTS' => service_path,
    'INFOPLIST_FILE' => '../../notification-service/Info.plist',
    'MARKETING_VERSION' => info.fetch('CFBundleShortVersionString').to_s,
    'CURRENT_PROJECT_VERSION' => info.fetch('CFBundleVersion').to_s,
    'APPLICATION_EXTENSION_API_ONLY' => 'YES',
    'TARGETED_DEVICE_FAMILY' => '1,2',
    'SWIFT_VERSION' => '5.0',
    'SKIP_INSTALL' => 'YES'
  )
end
service.build_configuration_list.default_configuration_name = host.build_configuration_list.default_configuration_name
project.save
