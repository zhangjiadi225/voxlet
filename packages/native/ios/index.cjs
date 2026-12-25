'use strict';

const path = require('node:path');

const prebuiltDir = path.join(__dirname, 'prebuilt');

module.exports = {
  prebuiltDir,
  xcframeworkPath: path.join(prebuiltDir, 'VoxletKit.xcframework'),
};
