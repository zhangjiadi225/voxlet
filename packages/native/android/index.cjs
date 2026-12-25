'use strict';

const path = require('node:path');

const prebuiltDir = path.join(__dirname, 'prebuilt');

module.exports = {
  prebuiltDir,
  aarPath: path.join(prebuiltDir, 'voxlet.aar'),
  jniLibsDir: path.join(prebuiltDir, 'jniLibs'),
  javaDir: path.join(prebuiltDir, 'java'),
  consumerRulesPath: path.join(prebuiltDir, 'consumer-rules.pro'),
};
