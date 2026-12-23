# zig from its PyPI wheel, unpacked into /opt/ziglang: ziglang.org is slow from the studio's
# network.
#
#   python3 zig.py <version> <uname -m>
#
# The wheel is the one manylinux build for the architecture; its sha256 is checked against what
# PyPI publishes for it before anything is unpacked.
import hashlib
import io
import json
import os
import sys
import urllib.request
import zipfile

# A socket silent for a minute is given up: `urlopen` waits for ever by default.
TIMEOUT = 60

version, arch = sys.argv[1], sys.argv[2]
meta = json.load(
    urllib.request.urlopen(f"https://pypi.org/pypi/ziglang/{version}/json", timeout=TIMEOUT)
)
wheel = next(
    u for u in meta["urls"] if "manylinux" in u["filename"] and f"_{arch}." in u["filename"]
)
data = urllib.request.urlopen(wheel["url"], timeout=TIMEOUT).read()
if hashlib.sha256(data).hexdigest() != wheel["digests"]["sha256"]:
    sys.exit(f"{wheel['filename']}: sha256 does not match PyPI's")
zipfile.ZipFile(io.BytesIO(data)).extractall("/opt")
os.chmod("/opt/ziglang/zig", 0o755)
