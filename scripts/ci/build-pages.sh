#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

site=dist/pages
# Start fresh so obsolete demo assets are left out of the Pages artifact.
rm -rf "$site"
mkdir -p "$site"
cp web/{index.html,site.css,site.js,demo.css,demo.js,demo-scene.webp,demo-scene-night.webp} assets/orbit-lens.svg "$site/"
touch "$site/.nojekyll"
