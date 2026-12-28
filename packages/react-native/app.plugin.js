// CocoaPods and Gradle resolve the exact target at native build time, including
// projects that skip Expo prebuild. Keep the existing plugin entry compatible.
module.exports = (config) => config;
