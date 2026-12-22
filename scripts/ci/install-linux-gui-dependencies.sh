#!/usr/bin/env bash
set -e

sudo apt-get update
sudo apt-get install -y \
  pkg-config \
  libxkbcommon-dev \
  libxkbcommon-x11-0 \
  libwayland-dev \
  libgtk-3-dev \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  libgl1-mesa-dev
