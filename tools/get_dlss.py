"""Fetches what the feature `dlss` needs to compile and run on Windows into the folder `sdk`, which git ignores.

NVIDIA's license has to be accepted first: https://github.com/NVIDIA/DLSS/blob/v310.9.1/LICENSE.txt
    python tools/get_dlss.py --accept-nvidia-license
"""

import hashlib
import io
import pathlib
import sys
import tarfile
import urllib.request
import zipfile

DLSS = "v310.9.1"  # the version that `dlss_wgpu` 6.0.1 is made for
VULKAN = "vulkan-sdk-1.4.370.0"
CLANG = "https://pypi.org/pypi/libclang/18.1.1/json"

HEADERS = [
    "nvsdk_ngx.h", "nvsdk_ngx_defs.h", "nvsdk_ngx_defs_dlssd.h", "nvsdk_ngx_defs_dlssg.h", "nvsdk_ngx_defs_vk.h",
    "nvsdk_ngx_helpers.h", "nvsdk_ngx_helpers_cuda.h", "nvsdk_ngx_helpers_d3d.h", "nvsdk_ngx_helpers_dlssd.h",
    "nvsdk_ngx_helpers_dlssd_d3d.h", "nvsdk_ngx_helpers_dlssd_vk.h", "nvsdk_ngx_helpers_dlssg.h",
    "nvsdk_ngx_helpers_dlssg_d3d.h", "nvsdk_ngx_helpers_dlssg_vk.h", "nvsdk_ngx_helpers_vk.h",
    "nvsdk_ngx_loader.h", "nvsdk_ngx_params.h",
    "nvsdk_ngx_params_dlssd.h", "nvsdk_ngx_params_dlssg.h", "nvsdk_ngx_standalone_common.h", "nvsdk_ngx_vk.h",
]  # fmt: skip
FILES = [f"include/{name}" for name in HEADERS] + [
    "LICENSE.txt",
    "doc/DLSS_Programming_Guide_Release.pdf",
    "lib/Windows_x86_64/x64/nvsdk_ngx_d.lib",
    "lib/Windows_x86_64/rel/nvngx_dlss.dll",
]

# What is run or linked has to be exactly what this was tried with.
SUMS = {
    "nvsdk_ngx_d.lib": "4b6cecad7f1906571c94010241f650e4a5457e64fad49ddaccb82de79f6c2999",
    "nvngx_dlss.dll": "3975567b8943c53acce397f2b72380092f84f162d00b0d2c7d08a1025c563983",
    "libclang.dll": "b13ec96d9a036d6c6c36dd09e00415ead7acc7fcfd40e721bf33ea86b3490f9d",
}

sdk = pathlib.Path(__file__).resolve().parent.parent / "sdk"


def get(url):
    ask = urllib.request.Request(url, headers={"User-Agent": "get-dlss"})
    with urllib.request.urlopen(ask, timeout=60) as answer:
        return answer.read()


def keep(path, data):
    if path.name in SUMS and hashlib.sha256(data).hexdigest() != SUMS[path.name]:
        sys.exit(f"{path.name} is not the file it should be; nothing of it was kept")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    print(f"{len(data) / 1e6:8.2f} MB  {path.relative_to(sdk)}")


def main():
    if "--accept-nvidia-license" not in sys.argv:
        sys.exit(__doc__)
    for name in FILES:
        path = sdk / "dlss" / name
        if not path.exists():
            keep(path, get(f"https://raw.githubusercontent.com/NVIDIA/DLSS/{DLSS}/{name}"))

    if not (sdk / "vulkan/Include/vulkan/vulkan.h").exists():
        data = get(f"https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/{VULKAN}.tar.gz")
        with tarfile.open(fileobj=io.BytesIO(data)) as pack:
            for member in pack.getmembers():
                parts = pathlib.PurePosixPath(member.name).parts[1:]
                if member.isfile() and parts[:1] == ("include",) and parts[-1].endswith(".h") and ".." not in parts:
                    path = sdk / "vulkan/Include" / pathlib.Path(*parts[1:])
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(pack.extractfile(member).read())
        print(f"{len(data) / 1e6:8.2f} MB  vulkan")

    if not (sdk / "clang/libclang.dll").exists():
        import json

        wheel = next(f["url"] for f in json.loads(get(CLANG))["urls"] if f["filename"].endswith("win_amd64.whl"))
        with zipfile.ZipFile(io.BytesIO(get(wheel))) as pack:
            name = next(n for n in pack.namelist() if n.endswith("libclang.dll"))
            keep(sdk / "clang/libclang.dll", pack.read(name))


main()
