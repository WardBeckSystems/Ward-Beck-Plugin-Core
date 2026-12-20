#!/bin/sh
# Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
# Links the runtime libraries as the unversioned .so names the linker looks for (build-shims/linux/lib, not in git).
set -e
library_directory=$(dirname "$0")/lib
mkdir -p "$library_directory"
for library in libjack.so.0 libX11-xcb.so.1; do
  library_path=$(ldconfig -p | awk -v library="$library" '$1==library{print $NF; exit}')
  [ -n "$library_path" ] && ln -sf "$library_path" "$library_directory/${library%.*}" || echo "missing $library" >&2
done
