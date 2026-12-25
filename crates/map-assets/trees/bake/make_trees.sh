#!/bin/sh
# Copyright (c) 2025-2026 Artem Bobkin.
# SPDX-License-Identifier: MIT
#
# Writes the five tree models and their brushes, into the folder above
# this one or into the directory given. Needs nothing but Python.
set -eu
src=$(cd "$(dirname "$0")" && pwd)
out=${1:-"$src/.."}
mkdir -p "$out"
python3 "$src/make_tree_models.py" "$out"
python3 "$src/make_broadleaf_model.py" "$out/tree_broadleaf.immtree"
python3 "$src/make_tree_brushes.py" "$out"
python3 "$src/make_broadleaf_brush.py" "$out/tree_broadleaf_brush.ktx"
