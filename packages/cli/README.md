# @voxlet/cli

Compile pixel art, sprite sheets and meshes into playable Voxlet scenes. Requires Node.js 18+, npm and curl. The first command downloads and verifies the matching desktop binary from GitHub Releases, then caches it.

```sh
npm install --save-dev --save-exact @voxlet/cli
npx voxlet schema pixel-grid --example > star.json
npx voxlet craft-pixel star.json --out-vxc star.vxc
npx voxlet check star.vxc
npx voxlet inspect star.vxc --summary --json
```

Keep `star.json` for editing. Load `star.vxc` in a player. The optional `setup` command installs the CLI globally, links skills and writes agent configuration. The steps above leave agent settings alone.

[Commands and setup paths](https://github.com/zhangjiadi225/voxlet/blob/main/docs/CLI.md) · [Play the star](https://github.com/zhangjiadi225/voxlet/#quick-start)
