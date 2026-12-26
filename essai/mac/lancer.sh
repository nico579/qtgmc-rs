#!/bin/sh
# Déplie les outils la première fois, puis lance l'essai en empêchant le Mac de s'endormir.
cd "$(dirname "$0")" || exit 1
[ -x outils/qtgmc ] || tar -xzf outils.tar.gz || exit 1
exec caffeinate -di outils/python/bin/python3.12 -I -X utf8 outils/essai.py "$@"
