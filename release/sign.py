"""Sign local release assets; needs `pip install cryptography`.
Private seed is read from a path, never printed or included in output artifacts.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

parser = argparse.ArgumentParser()
parser.add_argument("--seed", required=True, type=Path)
parser.add_argument("--version", required=True)
parser.add_argument("--dist", type=Path, default=Path("dist"))
args = parser.parse_args()
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?", args.version):
    raise SystemExit("Invalid release version")
binary = args.dist / "Poetrhymer.exe"
installer = args.dist / f"Poetrhymer-Setup-{args.version}-x64.exe"
for asset in (binary, installer):
    if not asset.is_file():
        raise SystemExit(f"Missing release asset: {asset.name}")
content = binary.read_bytes()
if not content.startswith(b"MZ") or len(content) > 100 * 1024 * 1024:
    raise SystemExit("Unsupported application binary or size for updater")
key = Ed25519PrivateKey.from_private_bytes(args.seed.read_bytes())
public = key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw).hex()
expected = Path(__file__).with_name("update-public-key.hex").read_text().strip()
if public != expected:
    raise SystemExit("Signing key does not match the public key embedded in the application")
manifest = {
    "version": args.version,
    "target": "x86_64-pc-windows-msvc",
    "url": f"https://github.com/SargeMadovsky/poetrhymer/releases/download/v{args.version}/Poetrhymer.exe",
    "sha256": hashlib.sha256(content).hexdigest(),
    "size": len(content),
}
data = (json.dumps(manifest, indent=2) + "\n").encode()
manifest_signature = key.sign(data)
key.public_key().verify(manifest_signature, data)
checksums = []
for asset, payload in ((binary, content), (installer, installer.read_bytes())):
    signature = key.sign(payload)
    key.public_key().verify(signature, payload)
    (asset.with_name(asset.name + ".sig")).write_bytes(signature)
    checksums.append(f"{hashlib.sha256(payload).hexdigest()}  {asset.name}")
(args.dist / "update.json").write_bytes(data)
(args.dist / "update.json.sig").write_bytes(manifest_signature)
(args.dist / "SHA256SUMS.txt").write_text("\n".join(checksums) + "\n", encoding="utf-8")
print("Release manifest and executable signatures generated and verified.")
