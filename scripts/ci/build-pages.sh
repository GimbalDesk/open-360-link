#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

site=dist/pages
# Start fresh so obsolete demo assets are left out of the Pages artifact.
rm -rf "$site"
mkdir -p "$site"
cp web/{index.html,site.css,site.js,demo.css,demo.js,demo-pickers.js,demo-scene.avif,demo-scene-night.avif,demo-scene.webp,demo-scene-night.webp} assets/orbit-lens.svg "$site/"
# The checked-in demo font is the regular Inter instance used by egui, encoded as WOFF2:
# hb-subset assets/fonts/Inter.ttf --unicodes=0020-007E,00A0-00FF,0400-045F,2000-206F,2190-2199,2212 \
#   --variations=opsz=14,wght=400 --name-IDs=0,1,2,3,4,5,6,13,14 -o /tmp/demo-inter.ttf
# fonttools ttLib.woff2 compress /tmp/demo-inter.ttf -o web/demo-inter.woff2
cp web/{demo-icons.svg,demo-inter.woff2} assets/fonts/Inter-LICENSE.txt "$site/"
touch "$site/.nojekyll"
