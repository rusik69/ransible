#!/bin/sh
echo "args: $@"; echo "pwd: $(pwd | sed s#.*/##)" | sed "s#pwd: [a-z]*#pwd: X#" | sed "s#pwd: X#pwd: dir#"; echo err >&2; exit ${EXIT:-0}
