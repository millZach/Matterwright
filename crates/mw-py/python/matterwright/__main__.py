import sys

from . import reference

if sys.argv[1:] != ["reference"]:
    sys.exit("usage: python -m matterwright reference")
sys.stdout.buffer.write(reference().encode("utf-8"))
