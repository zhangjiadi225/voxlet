"""One local model cache per process, one reply per measurement."""
import base64
from hashlib import sha256
import io
import json
from pathlib import Path
import sys

from landmarks import Features
from measure import measure
from planes import tensor


def inspect(features, req):
    path = Path(req["path"])
    if "sample_digest" not in req:
        return measure(features, path, req.get("rep"))
    # Decode the exact original pixels of a palette or grayscale PNG for
    # transport to the RGBA8 importer. Never rescale or edit artwork here.
    data = path.read_bytes()
    if sha256(data).hexdigest() != req["sample_digest"]:
        raise ValueError("Source changed while decoding")
    samples = tensor(io.BytesIO(data))
    return {"rgba": base64.b64encode(samples).decode("ascii")}


def serve(directory):
    features = Features(directory)
    for line in sys.stdin:
        try:
            req = json.loads(line)
            data = inspect(features, req)
            reply = json.dumps({"ok": True, "measurement": data}, allow_nan=False)
        except Exception as exc:
            reply = json.dumps({"ok": False, "error": str(exc)[:512]})
        print(reply, flush=True)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python -B worker.py <model-directory>")
    serve(Path(sys.argv[1]))
