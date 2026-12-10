#!/bin/sh
# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
# Links the runtime libraries as the unversioned .so names the linker looks for (build-shims/linux/lib, not in git).
set -e
d=$(dirname "$0")/lib
mkdir -p "$d"
for l in libjack.so.0 libX11-xcb.so.1; do
  p=$(ldconfig -p | awk -v l="$l" '$1==l{print $NF; exit}')
  [ -n "$p" ] && ln -sf "$p" "$d/${l%.*}" || echo "missing $l" >&2
done
